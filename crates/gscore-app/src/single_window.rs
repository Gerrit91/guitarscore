//! One window for all songs: a second start hands its file to the window that is open and ends.
//!
//! The open window listens on the loopback address and leaves the port and a secret in a
//! private file in the settings folder (as the automation channel does). All a start can ask
//! for is a file to open and the window to come forward. Whatever goes wrong, the start opens
//! a window of its own, so no file is ever lost to this.

use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use gscore_automation::connection::{self, Connection};
use gscore_automation::token;
use serde::{Deserialize, Serialize};

/// The longest request read, in bytes.
const MAX_REQUEST: u64 = 64 * 1024;
/// How long either side waits for the other.
const WAIT: Duration = Duration::from_secs(2);
const DONE: &str = "ok";

/// What a start asks of the open window.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Request {
    token: String,
    /// The song, as a complete path; without one the window only comes forward.
    file: Option<PathBuf>,
    /// The desktop's permission to come forward, which the start was given.
    activation: Option<String>,
}

/// Brings the window forward, from any thread, with the desktop's permission if there is one.
pub type Raise = Box<dyn Fn(Option<String>) + Send>;

/// The open window's end: the files that starts handed over.
pub(crate) struct Listener {
    files: Receiver<Option<PathBuf>>,
    raise: Arc<Mutex<Raise>>,
    path: PathBuf,
}

impl std::fmt::Debug for Listener {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Listener")
            .field("path", &self.path)
            .finish()
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        connection::remove(&self.path, std::process::id());
    }
}

impl Listener {
    /// Listens for starts of this same program; `None` (and a line in the log) if it cannot.
    pub(crate) fn start(raise: Raise) -> Option<Self> {
        match Self::at(&file()?, &identity(), raise) {
            Ok(listener) => Some(listener),
            Err(error) => {
                log::warn!("files open in a window of their own: {error}");
                None
            }
        }
    }

    pub(crate) fn at(path: &Path, identity: &str, raise: Raise) -> Result<Self, String> {
        let socket = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|e| e.to_string())?;
        let addr = socket.local_addr().map_err(|e| e.to_string())?;
        let secret = token::generate();
        let (sender, files) = channel();
        let raise = Arc::new(Mutex::new(raise));
        let record = Connection {
            addr: addr.to_string(),
            token: secret.clone(),
            pid: std::process::id(),
            version: identity.to_owned(),
        };
        let own = Arc::clone(&raise);
        // It ends with the process; once the window is gone it turns every start away.
        std::thread::Builder::new()
            .name("single window".to_owned())
            .spawn(move || {
                for stream in socket.incoming().flatten() {
                    if answer(stream, &secret, &sender, &own).is_none() {
                        log::debug!("a start was turned away");
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        connection::write(path, &record)?;
        Ok(Listener {
            files,
            raise,
            path: path.to_path_buf(),
        })
    }

    /// Replaces how the window comes forward.
    pub(crate) fn set_raise(&self, raise: Raise) {
        *self.raise.lock().unwrap_or_else(PoisonError::into_inner) = raise;
    }

    /// The next start: `Some(None)` only asked for the window.
    pub(crate) fn next(&self) -> Option<Option<PathBuf>> {
        self.files.try_recv().ok()
    }
}

/// Takes one request; `None` if it is not one of ours or the window is gone.
fn answer(
    mut stream: TcpStream,
    secret: &str,
    files: &Sender<Option<PathBuf>>,
    raise: &Mutex<Raise>,
) -> Option<()> {
    stream.set_read_timeout(Some(WAIT)).ok()?;
    stream.set_write_timeout(Some(WAIT)).ok()?;
    let mut line = String::new();
    BufReader::new((&stream).take(MAX_REQUEST))
        .read_line(&mut line)
        .ok()?;
    let request: Request = serde_json::from_str(&line).ok()?;
    if !token::matches(Some(secret), &request.token) {
        return None;
    }
    files.send(request.file).ok()?;
    raise.lock().unwrap_or_else(PoisonError::into_inner)(request.activation);
    writeln!(stream, "{DONE}").ok()
}

/// Hands `file` to the open window of this same program, or only brings it forward. Whether
/// there was one that took it.
pub(crate) fn hand_over(file: Option<&Path>) -> bool {
    // The desktop gives it to the program it starts, not to the one that is open.
    let activation = ["XDG_ACTIVATION_TOKEN", "DESKTOP_STARTUP_ID"]
        .into_iter()
        .find_map(|name| std::env::var(name).ok().filter(|value| !value.is_empty()));
    self::file().is_some_and(|at| hand_over_at(&at, &identity(), file, activation).is_some())
}

pub(crate) fn hand_over_at(
    at: &Path,
    identity: &str,
    file: Option<&Path>,
    activation: Option<String>,
) -> Option<()> {
    let open = connection::read(at).ok()?;
    if open.version != identity {
        return None;
    }
    let file = match file {
        Some(file) => Some(std::path::absolute(file).ok()?),
        None => None,
    };
    let request = Request {
        token: open.token.clone(),
        file,
        activation,
    };
    let request = serde_json::to_string(&request).ok()?;
    let mut stream = TcpStream::connect_timeout(&open.socket_addr().ok()?, WAIT).ok()?;
    stream.set_read_timeout(Some(WAIT)).ok()?;
    stream.set_write_timeout(Some(WAIT)).ok()?;
    writeln!(stream, "{request}").ok()?;
    let mut answer = String::new();
    BufReader::new((&stream).take(64))
        .read_line(&mut answer)
        .ok()?;
    (answer.trim() == DONE).then_some(())
}

/// Where the open window on this screen leaves its port: one on another screen is not seen.
fn file() -> Option<PathBuf> {
    let mut hasher = DefaultHasher::new();
    for name in ["WAYLAND_DISPLAY", "DISPLAY"] {
        std::env::var_os(name).hash(&mut hasher);
    }
    let name = format!("window-{:016x}.json", hasher.finish());
    Some(gscore_session::default_config_dir()?.join(name))
}

/// The very same program: another version, or a newer build of it, has its own window.
fn identity() -> String {
    // An AppImage runs from another folder each time.
    let program = std::env::var_os("APPIMAGE")
        .map(PathBuf::from)
        .or_else(|| std::env::current_exe().ok())
        .unwrap_or_default();
    let changed = std::fs::metadata(&program).and_then(|data| data.modified());
    let mut hasher = DefaultHasher::new();
    program.hash(&mut hasher);
    changed.ok().hash(&mut hasher);
    format!("{} {:016x}", gscore_version::VERSION, hasher.finish())
}

/// A folder of a test's own, removed after it.
#[cfg(test)]
pub(crate) struct Folder(pub(crate) PathBuf);

#[cfg(test)]
impl Folder {
    pub(crate) fn new() -> Self {
        let folder = std::env::temp_dir().join(format!("gscore-window-{}", token::generate()));
        let _ = std::fs::create_dir_all(&folder);
        Folder(folder)
    }
}

#[cfg(test)]
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    fn nothing() -> Raise {
        Box::new(|_| {})
    }

    #[test]
    fn a_second_start_hands_its_file_over() {
        let dir = Folder::new();
        let at = dir.0.join("window.json");
        assert!(
            hand_over_at(&at, "v1", None, None).is_none(),
            "none is open"
        );

        let (raised, seen) = channel();
        let raise: Raise = Box::new(move |activation| raised.send(activation).unwrap());
        let open = Listener::at(&at, "v1", raise).unwrap();
        let song = dir.0.join("a song \u{e9}.gp");
        let asked = hand_over_at(&at, "v1", Some(&song), Some("token".to_owned()));
        assert!(asked.is_some());
        assert_eq!(open.next(), Some(Some(song)));
        assert_eq!(seen.recv().unwrap().as_deref(), Some("token"));
        // Without a file the window only comes forward.
        assert!(hand_over_at(&at, "v1", None, None).is_some());
        assert_eq!(open.next(), Some(None));
        assert_eq!(open.next(), None);
        // A path is complete: the open window has another current folder.
        assert!(hand_over_at(&at, "v1", Some(Path::new("song.gp")), None).is_some());
        assert!(open.next().unwrap().unwrap().is_absolute());
    }

    #[test]
    fn another_build_or_a_wrong_secret_is_turned_away() {
        let dir = Folder::new();
        let at = dir.0.join("window.json");
        let open = Listener::at(&at, "v1", nothing()).unwrap();
        assert!(hand_over_at(&at, "v2", None, None).is_none());
        let mut record = connection::read(&at).unwrap();
        record.token = token::generate();
        connection::write(&at, &record).unwrap();
        assert!(hand_over_at(&at, "v1", None, None).is_none());
        assert_eq!(open.next(), None);
    }

    #[test]
    fn a_closed_window_takes_nothing() {
        let dir = Folder::new();
        let at = dir.0.join("window.json");
        let open = Listener::at(&at, "v1", nothing()).unwrap();
        let record = connection::read(&at).unwrap();
        drop(open);
        assert!(!at.exists());
        // As after a crash, or a start just before the window closed.
        connection::write(&at, &record).unwrap();
        assert!(hand_over_at(&at, "v1", None, None).is_none());
    }
}
