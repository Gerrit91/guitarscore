//! The file a running app leaves behind so tools can find the channel.
//!
//! Only `--control` asks the app to listen, and it writes this record to the user's config
//! directory (next to the settings, `config.toml`) with mode 0600 on Unix. It holds the loopback
//! address, the token, the process id and the app version, so `gscore-cli mcp` and tests
//! need no arguments. The file is removed when the app exits; a stale one is detected by
//! the pid (best effort) or by the connection failing.

use std::net::SocketAddr;
use std::path::Path;

use serde::{Deserialize, Serialize};

/// The most a connection file may hold, in bytes.
pub const MAX_CONNECTION_BYTES: u64 = 4096;

/// What the app publishes while its control channel listens.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Connection {
    /// The loopback address, such as `127.0.0.1:4317`.
    pub addr: String,
    /// The token every connection must present.
    pub token: String,
    /// The app's process id, so a stale file can be told from a live one.
    pub pid: u32,
    /// The app's version, for the greeting.
    pub version: String,
}

impl Connection {
    /// The address, which must be a loopback address: a connection file is not a way to
    /// make a tool talk to another machine.
    pub fn socket_addr(&self) -> Result<SocketAddr, String> {
        let addr: SocketAddr = self
            .addr
            .parse()
            .map_err(|e| format!("the connection file's address is not valid: {e}"))?;
        if !addr.ip().is_loopback() {
            return Err(format!(
                "the connection file's address {} is not a loopback address",
                addr.ip()
            ));
        }
        Ok(addr)
    }
}

/// Reads and checks the connection file at `path`.
pub fn read(path: &Path) -> Result<Connection, String> {
    check_private(path)?;
    let metadata = std::fs::metadata(path)
        .map_err(|e| format!("cannot read the connection file {}: {e}", path.display()))?;
    if metadata.len() > MAX_CONNECTION_BYTES {
        return Err(format!(
            "the connection file {} is too large",
            path.display()
        ));
    }
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("cannot read the connection file {}: {e}", path.display()))?;
    let connection: Connection = serde_json::from_str(&text)
        .map_err(|e| format!("the connection file {} is not valid: {e}", path.display()))?;
    connection.socket_addr()?;
    if !crate::token::valid_shape(&connection.token) {
        return Err("the connection file's token is not valid".to_owned());
    }
    Ok(connection)
}

/// Writes `connection` to `path` atomically and privately (mode 0600 on Unix; on Windows an
/// access list of the user and SYSTEM only, set when the file is created).
///
/// A tool reading the file never sees half of it, and another user cannot read the token.
/// `craft-atomic` writes and renames it (on Windows waiting out a scanner or indexer that
/// holds the old file); on Windows the private access list is set when the stage is created,
/// so the token is never readable by another account, not even while it is written.
pub fn write(path: &Path, connection: &Connection) -> Result<(), String> {
    let text = serde_json::to_vec_pretty(connection)
        .map_err(|e| format!("cannot encode the connection file: {e}"))?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("cannot make {}: {e}", dir.display()))?;
    }
    #[cfg(windows)]
    let temporary = path.with_extension("json.tmp");
    #[cfg(windows)]
    let write = || -> std::io::Result<()> {
        use craft_platform::owner_only;
        let _ = std::fs::remove_file(&temporary);
        let me = owner_only::current_user_sid()?;
        owner_only::create_private_file(&temporary, &me, &text)?;
        // A move within the folder keeps the file's own access list.
        craft_atomic::retry_rename(craft_atomic::RenameRetry::platform(), || {
            std::fs::rename(&temporary, path)
        })
    };
    #[cfg(not(windows))]
    let write = || -> std::io::Result<()> {
        craft_atomic::WriteOptions::default()
            .with_new_file_permissions(craft_atomic::NewFilePermissions::Private)
            .atomic_write(path, &text)?;
        // An existing file keeps its mode through the atomic write; a token file must be
        // private, also when an older version or a person left it readable.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).map_err(
                |e| {
                    std::io::Error::new(
                        e.kind(),
                        format!("cannot make {} private: {e}", path.display()),
                    )
                },
            )?;
        }
        Ok(())
    };
    write().map_err(|e| {
        #[cfg(windows)]
        let _ = std::fs::remove_file(&temporary);
        write_failure(path, e)
    })
}

/// How a failed write of the connection file is told to the user.
#[cfg(windows)]
fn write_failure(path: &Path, error: std::io::Error) -> String {
    format!("cannot write {}: {error}", path.display())
}

/// How a failed write of the connection file is told to the user.
#[cfg(not(windows))]
fn write_failure(_path: &Path, error: std::io::Error) -> String {
    // `craft-atomic`'s message names the file and says whether the old one was kept.
    error.to_string()
}

/// Removes the connection file, if it is still the one this process wrote.
pub fn remove(path: &Path, pid: u32) {
    // Only remove a record that is ours: another app instance may have replaced it. A
    // file too large to be ours is left alone.
    let too_large = std::fs::metadata(path)
        .map(|metadata| metadata.len() > MAX_CONNECTION_BYTES)
        .unwrap_or(true);
    if too_large {
        return;
    }
    if let Ok(text) = std::fs::read_to_string(path)
        && let Ok(connection) = serde_json::from_str::<Connection>(&text)
        && connection.pid == pid
    {
        let _ = std::fs::remove_file(path);
    }
}

/// Refuses a connection file other users can read, where the platform reports modes.
fn check_private(path: &Path) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(path)
            .map_err(|e| format!("cannot read the connection file {}: {e}", path.display()))?
            .permissions()
            .mode();
        if mode & 0o077 != 0 {
            return Err(format!(
                "{} is readable by other users; make it private (chmod 600 {})",
                path.display(),
                path.display()
            ));
        }
    }
    #[cfg(windows)]
    {
        use craft_platform::owner_only;
        let unreadable =
            |e: std::io::Error| format!("cannot check who may read {}: {e}", path.display());
        let me = owner_only::current_user_sid().map_err(unreadable)?;
        let (sddl, _) =
            owner_only::read_with_sddl(path, MAX_CONNECTION_BYTES).map_err(unreadable)?;
        if let Some(why) = owner_only::foreign_access(&sddl, &me) {
            return Err(format!(
                "{} may be read by other users ({why}); remove it and start the app again",
                path.display()
            ));
        }
    }
    #[cfg(not(any(unix, windows)))]
    let _ = path;
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::*;

    /// A path in a fresh temporary folder, removed by `Drop`.
    struct TempPath(std::path::PathBuf);

    impl TempPath {
        fn new(name: &str) -> Self {
            // The clock can give two parallel tests the same time; the counter keeps
            // their folders apart.
            static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let unique = format!(
                "gscore-automation-{}-{}-{n}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_nanos())
                    .unwrap_or(0)
            );
            TempPath(std::env::temp_dir().join(unique).join(name))
        }
    }

    impl Drop for TempPath {
        fn drop(&mut self) {
            if let Some(dir) = self.0.parent() {
                let _ = std::fs::remove_dir_all(dir);
            }
        }
    }

    fn sample() -> Connection {
        Connection {
            addr: "127.0.0.1:4317".to_owned(),
            token: "0123456789abcdef0123456789abcdef".to_owned(),
            pid: std::process::id(),
            version: "v0.4.0".to_owned(),
        }
    }

    #[test]
    fn a_written_file_reads_back() {
        let path = TempPath::new("control.json");
        write(&path.0, &sample()).unwrap();
        assert_eq!(read(&path.0).unwrap(), sample());
    }

    #[test]
    fn the_file_is_private_on_unix() {
        let path = TempPath::new("control.json");
        write(&path.0, &sample()).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = std::fs::metadata(&path.0).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
    }

    #[test]
    fn a_public_file_is_refused_and_explained_on_unix() {
        let path = TempPath::new("control.json");
        write(&path.0, &sample()).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(&path.0, std::fs::Permissions::from_mode(0o644)).unwrap();
            let error = read(&path.0).unwrap_err();
            assert!(error.contains("private"), "{error}");
        }
    }

    /// Rewriting makes the file private again, so a readable file left by an older version
    /// (or by a person) does not keep the token readable.
    #[cfg(unix)]
    #[test]
    fn a_rewrite_makes_a_readable_file_private_again() {
        use std::os::unix::fs::PermissionsExt as _;

        let path = TempPath::new("control.json");
        write(&path.0, &sample()).unwrap();
        std::fs::set_permissions(&path.0, std::fs::Permissions::from_mode(0o644)).unwrap();
        write(&path.0, &sample()).unwrap();
        let mode = std::fs::metadata(&path.0).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        assert_eq!(read(&path.0).unwrap(), sample());
    }

    #[test]
    fn a_remote_address_is_refused() {
        let mut connection = sample();
        connection.addr = "192.168.1.2:4317".to_owned();
        assert!(connection.socket_addr().is_err());
        connection.addr = "not an address".to_owned();
        assert!(connection.socket_addr().is_err());
    }

    #[test]
    fn an_oversized_or_broken_file_is_refused() {
        let path = TempPath::new("control.json");
        write(&path.0, &sample()).unwrap();
        std::fs::write(&path.0, vec![b'x'; 10_000]).unwrap();
        assert!(read(&path.0).is_err());
        std::fs::write(&path.0, "{\"addr\":").unwrap();
        assert!(read(&path.0).is_err());
        let mut connection = sample();
        connection.token = "bad token".to_owned();
        write(&path.0, &connection).unwrap();
        assert!(read(&path.0).is_err());
    }

    #[test]
    fn removing_only_takes_this_process_file() {
        let path = TempPath::new("control.json");
        let mut other = sample();
        other.pid = sample().pid.saturating_add(1);
        write(&path.0, &other).unwrap();
        remove(&path.0, sample().pid);
        assert!(path.0.exists());
        remove(&path.0, other.pid);
        assert!(!path.0.exists());
    }
}
