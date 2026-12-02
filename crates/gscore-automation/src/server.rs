//! The listener: loopback TCP, a token handshake, and one thread per connection.
//!
//! The app never blocks on the socket. A connection thread reads one request line, hands
//! it to the app through [`Link::try_recv`]'s channel together with a sender for the reply,
//! and waits for the app to answer (between frames). The app drains the channel in
//! [`Link::try_recv`] and calls [`Inbound::answer`]; it can take several frames to answer
//! (opening a song, rendering audio, taking a screenshot), so the connection thread waits
//! up to [`REQUEST_TIMEOUT`].
//!
//! Bounds: at most [`MAX_CONNECTIONS`] connections at once, a 2 s handshake, an 8 MiB line
//! and one request in flight per connection. A client that breaks a rule only loses its own
//! connection; nothing here can hurt the app or another client.
//!
//! The listener takes a [`Waker`]: eframe repaints only on input, so a request that arrives
//! while the window is idle must ask for a frame, or it would wait forever.

use std::io::{BufReader, Write as _};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use crate::connection::Connection;
use crate::protocol::{self, Hello, Reply, Request, Welcome};
use crate::token;

/// How long the handshake may take once a client connects.
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(2);
/// How long the app may take to answer one request (audio rendering is the slow one).
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(600);
/// How often the listener checks whether it should stop.
const ACCEPT_POLL: Duration = Duration::from_millis(20);
/// The most connections served at once.
pub const MAX_CONNECTIONS: usize = 8;

/// One request from a client, with the sender its reply goes to.
#[derive(Debug)]
pub struct Inbound {
    /// What the client asked.
    pub request: Request,
    /// Where the reply goes. If the app drops this without sending, the client is told the
    /// request failed.
    pub reply: Sender<Reply>,
}

impl Inbound {
    /// Answers the request.
    pub fn answer(self, reply: Reply) {
        let _ = self.reply.send(reply);
    }
}

/// A callback that asks the app for a frame.
type WakeFn = Arc<dyn Fn() + Send + Sync>;

/// Asks the app for a frame, so it drains requests even while its window is idle.
#[derive(Clone, Default)]
pub struct Waker {
    inner: Arc<Mutex<Option<WakeFn>>>,
}

impl std::fmt::Debug for Waker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Waker")
            .field(
                "set",
                &self
                    .inner
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .is_some(),
            )
            .finish()
    }
}

impl Waker {
    /// Sets the callback (usually `egui::Context::request_repaint`).
    pub fn set(&self, wake: impl Fn() + Send + Sync + 'static) {
        let mut slot = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        *slot = Some(Arc::new(wake));
    }

    /// Asks for a frame, if the app set a callback. Work that finishes off the UI thread
    /// (a screenshot, a render) calls it too, so its reply does not wait for input.
    pub fn wake(&self) {
        let callback = self
            .inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        if let Some(callback) = callback {
            callback();
        }
    }

    /// Whether a callback was set.
    pub fn is_set(&self) -> bool {
        self.inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_some()
    }
}

/// A running control channel: its address, the receiving end of its requests, and its
/// threads. Dropping it stops the listener.
pub struct Link {
    addr: SocketAddr,
    token: String,
    inbound: Receiver<Inbound>,
    waker: Waker,
    stop: Arc<AtomicBool>,
    listener: Option<std::thread::JoinHandle<()>>,
}

impl std::fmt::Debug for Link {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Link")
            .field("addr", &self.addr)
            .field("open", &self.listener.is_some())
            .finish_non_exhaustive()
    }
}

impl Link {
    /// Starts listening on `addr`, which must be a loopback address, with `token` as the
    /// shared secret and `version` for the greeting.
    pub fn start(
        addr: SocketAddr,
        token: String,
        version: impl Into<Arc<str>>,
    ) -> Result<Self, String> {
        if !addr.ip().is_loopback() {
            return Err(format!(
                "the control channel only listens on a loopback address, not {}",
                addr.ip()
            ));
        }
        if !token::valid_shape(&token) {
            return Err(
                "the control token must be 16 to 128 letters, digits, '-' or '_'".to_owned(),
            );
        }
        let listener =
            TcpListener::bind(addr).map_err(|e| format!("cannot listen on {addr}: {e}"))?;
        let addr = listener
            .local_addr()
            .map_err(|e| format!("cannot read the control channel's address: {e}"))?;
        listener
            .set_nonblocking(true)
            .map_err(|e| format!("cannot make the control channel non-blocking: {e}"))?;

        let (sender, inbound) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let waker = Waker::default();
        let version: Arc<str> = version.into();
        let token = Arc::<str>::from(token);
        let active = Arc::new(AtomicUsize::new(0));

        let thread_stop = Arc::clone(&stop);
        let thread_token = Arc::clone(&token);
        let thread_waker = waker.clone();
        let thread_active = Arc::clone(&active);
        let spawned = std::thread::Builder::new()
            .name("gscore-control".to_owned())
            .spawn(move || {
                serve(
                    listener,
                    sender,
                    thread_token,
                    version,
                    thread_waker,
                    thread_stop,
                    thread_active,
                );
            });
        let spawned = match spawned {
            Ok(handle) => handle,
            Err(e) => return Err(format!("cannot start the control channel: {e}")),
        };
        Ok(Link {
            addr,
            token: token.to_string(),
            inbound,
            waker,
            stop,
            listener: Some(spawned),
        })
    }

    /// The address clients connect to (the port may be the one the system chose).
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// The token clients must present.
    pub fn token(&self) -> &str {
        &self.token
    }

    /// The app's frame waker.
    pub fn waker(&self) -> &Waker {
        &self.waker
    }

    /// The connection file record for a running app.
    pub fn connection(&self, pid: u32, version: impl Into<String>) -> Connection {
        Connection {
            addr: self.addr.to_string(),
            token: self.token.clone(),
            pid,
            version: version.into(),
        }
    }

    /// The next request, if one is waiting.
    pub fn try_recv(&self) -> Option<Inbound> {
        self.inbound.try_recv().ok()
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // Wake a listener that is between two polls.
        let _ = TcpStream::connect_timeout(&self.addr, ACCEPT_POLL);
        if let Some(listener) = self.listener.take() {
            let _ = listener.join();
        }
    }
}

/// The listener thread: accepts connections until the link is dropped.
fn serve(
    listener: TcpListener,
    sender: Sender<Inbound>,
    token: Arc<str>,
    version: Arc<str>,
    waker: Waker,
    stop: Arc<AtomicBool>,
    active: Arc<AtomicUsize>,
) {
    while !stop.load(Ordering::Relaxed) {
        match listener.accept() {
            Ok((stream, _)) => {
                // The listener is non-blocking so it can notice `stop`; on macOS, the BSDs
                // and Windows an accepted socket inherits that, and its read timeouts would
                // then fail at once with `WouldBlock`. Connections block (with timeouts).
                if stream.set_nonblocking(false).is_err() {
                    continue;
                }
                if active.fetch_add(1, Ordering::Relaxed) >= MAX_CONNECTIONS {
                    active.fetch_sub(1, Ordering::Relaxed);
                    refuse_busy(stream);
                    continue;
                }
                let sender = sender.clone();
                let token = Arc::clone(&token);
                let version = Arc::clone(&version);
                let waker = waker.clone();
                let thread_active = Arc::clone(&active);
                let spawned = std::thread::Builder::new()
                    .name("gscore-control-connection".to_owned())
                    .spawn(move || {
                        serve_connection(stream, sender, &token, &version, &waker);
                        thread_active.fetch_sub(1, Ordering::Relaxed);
                    });
                if spawned.is_err() {
                    active.fetch_sub(1, Ordering::Relaxed);
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(ACCEPT_POLL);
            }
            Err(_) => {
                // A listener error is usually fatal; retry after a pause rather than
                // spin, and let the app keep running when the channel cannot.
                std::thread::sleep(ACCEPT_POLL);
            }
        }
    }
}

/// Tells a client the channel is full, then closes.
fn refuse_busy(mut stream: TcpStream) {
    let _ = stream.set_write_timeout(Some(HANDSHAKE_TIMEOUT));
    let welcome = Welcome::refused("the app has too many control connections open");
    let _ = stream.write_all(welcome.to_line().as_bytes());
    let _ = stream.flush();
}

/// One connection: handshake, then request/reply until it closes.
fn serve_connection(
    stream: TcpStream,
    sender: Sender<Inbound>,
    token: &str,
    version: &str,
    waker: &Waker,
) {
    let _ = stream.set_write_timeout(Some(HANDSHAKE_TIMEOUT));
    let reader = match stream.try_clone() {
        Ok(reader) => reader,
        Err(_) => return,
    };
    let _ = reader.set_read_timeout(Some(HANDSHAKE_TIMEOUT));
    let mut reader = BufReader::new(reader);
    let mut writer = stream;

    // The handshake: one line with the token.
    let hello = match protocol::read_line(&mut reader, protocol::MAX_HELLO_BYTES) {
        Ok(Some(line)) => line,
        _ => return,
    };
    let accepted = match serde_json::from_str::<Hello>(&hello) {
        Ok(hello) => token::valid_shape(&hello.token) && token::matches(Some(token), &hello.token),
        Err(_) => false,
    };
    if !accepted {
        let welcome = Welcome::refused("the control token was not accepted");
        let _ = writer.write_all(welcome.to_line().as_bytes());
        let _ = writer.flush();
        return;
    }
    let welcome = Welcome::accepted(version);
    if writer
        .write_all(welcome.to_line().as_bytes())
        .and_then(|()| writer.flush())
        .is_err()
    {
        return;
    }

    // Requests: one line each, one reply each.
    let _ = reader.get_ref().set_read_timeout(Some(REQUEST_TIMEOUT));
    let _ = writer.set_write_timeout(Some(REQUEST_TIMEOUT));
    loop {
        let line = match protocol::read_line(&mut reader, protocol::MAX_LINE_BYTES) {
            Ok(Some(line)) => line,
            // The client closed, or sent a line too long to recover from.
            _ => return,
        };
        let request = match serde_json::from_str::<Request>(&line) {
            Ok(request) => request,
            Err(error) => {
                let id = protocol::salvaged_id(&line);
                let reply = Reply::failed(id, "bad-request", format!("not a request: {error}"));
                if write_reply(&mut writer, &reply).is_err() {
                    return;
                }
                continue;
            }
        };
        let id = request.id;
        let (reply_sender, reply_receiver) = mpsc::channel();
        let inbound = Inbound {
            request,
            reply: reply_sender,
        };
        if sender.send(inbound).is_err() {
            return;
        }
        // The app may be idle; ask it for a frame so it drains the request.
        waker.wake();
        let reply = reply_receiver.recv_timeout(REQUEST_TIMEOUT);
        let reply = match reply {
            Ok(reply) => reply,
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                let reply = Reply::failed(id, "failed", "the app dropped the request");
                let _ = write_reply(&mut writer, &reply);
                return;
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                let reply = Reply::failed(id, "timeout", "the app did not answer in time");
                let _ = write_reply(&mut writer, &reply);
                return;
            }
        };
        // The id must be the client's, whatever the app put there.
        let reply = Reply { id, ..reply };
        if write_reply(&mut writer, &reply).is_err() {
            return;
        }
    }
}

/// Writes one reply line.
fn write_reply(writer: &mut TcpStream, reply: &Reply) -> std::io::Result<()> {
    writer
        .write_all(reply.to_line().as_bytes())
        .and_then(|()| writer.flush())
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::arithmetic_side_effects
    )]

    use super::*;
    use crate::client::Client;
    use serde_json::json;
    use std::sync::atomic::AtomicUsize;
    use std::time::Instant;

    /// Answers every request until `done`, as the app does between frames.
    fn serve_until(link: &Link, done: impl Fn() -> bool, answered: &AtomicUsize) {
        let started = Instant::now();
        while !done() && started.elapsed() < Duration::from_secs(10) {
            if let Some(inbound) = link.try_recv() {
                let reply = match inbound.request.method.as_str() {
                    "echo" => Reply::ok(inbound.request.id, inbound.request.params.clone()),
                    "slow" => {
                        std::thread::sleep(Duration::from_millis(30));
                        Reply::ok(inbound.request.id, json!("done"))
                    }
                    _ => Reply::failed(inbound.request.id, "unknown-method", "no such method"),
                };
                inbound.answer(reply);
                answered.fetch_add(1, Ordering::Relaxed);
            } else {
                std::thread::sleep(Duration::from_millis(2));
            }
        }
    }

    #[test]
    fn a_client_authenticates_and_round_trips_requests() {
        let link = Link::start("127.0.0.1:0".parse().unwrap(), token::generate(), "test").unwrap();
        let addr = link.addr();
        let token = link.token().to_owned();
        let answered = AtomicUsize::new(0);
        let wakes = Arc::new(AtomicUsize::new(0));
        let woken = Arc::clone(&wakes);
        link.waker().set(move || {
            woken.fetch_add(1, Ordering::Relaxed);
        });

        let client = std::thread::spawn(move || {
            let mut client = Client::connect(addr, token).unwrap();
            assert_eq!(
                client.call("echo", json!({"n": 1})).unwrap(),
                json!({"n": 1})
            );
            assert_eq!(client.call("slow", json!({})).unwrap(), json!("done"));
            let error = client.call("nope", json!({})).unwrap_err();
            assert!(error.contains("no such method"), "{error}");
            // The connection survives an error reply.
            assert_eq!(
                client.call("echo", json!({"n": 2})).unwrap(),
                json!({"n": 2})
            );
        });

        serve_until(&link, || client.is_finished(), &answered);
        client.join().unwrap();
        assert_eq!(answered.load(Ordering::Relaxed), 4);
        assert!(wakes.load(Ordering::Relaxed) >= 4, "the app was woken");
    }

    #[test]
    fn a_wrong_token_is_refused() {
        let link = Link::start("127.0.0.1:0".parse().unwrap(), token::generate(), "test").unwrap();
        let addr = link.addr();
        let wrong = token::generate();
        let error = Client::connect(addr, wrong.clone()).unwrap_err();
        assert!(error.contains("token"), "{error}");
        // The refusal never echoes the secret, not even the wrong one.
        assert!(!error.contains(&wrong), "{error}");
    }

    #[test]
    fn a_wrong_token_of_another_shape_is_refused_without_echoing_it() {
        let link = Link::start("127.0.0.1:0".parse().unwrap(), token::generate(), "test").unwrap();
        let addr = link.addr();
        let error = Client::connect(addr, "short").unwrap_err();
        assert!(!error.contains("short"), "{error}");
    }

    #[test]
    fn a_channel_must_listen_on_loopback_with_a_real_token() {
        let addr: SocketAddr = "0.0.0.0:0".parse().unwrap();
        assert!(Link::start(addr, token::generate(), "test").is_err());
        let addr: SocketAddr = "127.0.0.1:0".parse().unwrap();
        assert!(Link::start(addr, String::new(), "test").is_err());
        assert!(Link::start(addr, "short".to_owned(), "test").is_err());
    }

    #[test]
    fn the_connection_record_names_the_listening_port() {
        let link = Link::start("127.0.0.1:0".parse().unwrap(), token::generate(), "test").unwrap();
        let record = link.connection(42, "v1.2.3");
        assert_eq!(record.pid, 42);
        assert_eq!(record.socket_addr().unwrap(), link.addr());
        assert_eq!(record.token, link.token());
    }

    #[test]
    fn dropping_the_link_stops_the_listener() {
        let link = Link::start("127.0.0.1:0".parse().unwrap(), token::generate(), "test").unwrap();
        let addr = link.addr();
        let token = link.token().to_owned();
        drop(link);
        assert!(Client::connect(addr, token).is_err());
    }

    #[test]
    fn a_connection_that_sends_nonsense_is_answered_and_closed_without_hurting_the_app() {
        use std::io::{BufRead as _, BufReader, Write as _};
        let link = Link::start("127.0.0.1:0".parse().unwrap(), token::generate(), "test").unwrap();
        let stream = TcpStream::connect(link.addr()).unwrap();
        let mut writer = stream.try_clone().unwrap();
        let mut reader = BufReader::new(stream);
        let hello = format!("{{\"token\":\"{}\"}}\n", link.token());
        writer.write_all(hello.as_bytes()).unwrap();
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        assert!(line.contains("\"ok\":true"), "{line}");
        writer.write_all(b"this is not json\n").unwrap();
        line.clear();
        reader.read_line(&mut line).unwrap();
        assert!(line.contains("bad-request"), "{line}");
    }
}
