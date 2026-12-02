//! The client side of the control channel, used by tests and `gscore-cli`.
//!
//! One [`Client`] keeps one authenticated connection and sends one request at a time; a
//! lost connection is reopened on the next call, which is what a long-running MCP server
//! needs when the app restarts.

use std::io::{BufReader, Write as _};
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

use serde_json::Value;

use crate::connection::Connection;
use crate::protocol::{self, Hello, MAX_LINE_BYTES, Reply, Request, Welcome};

/// How long a connect attempt may take.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
/// How long to wait for a reply: longer than the server's own request timeout, so its
/// "timeout" reply arrives before this one.
const REPLY_TIMEOUT: Duration = Duration::from_secs(620);

/// A client for one app's control channel.
#[derive(Debug)]
pub struct Client {
    addr: SocketAddr,
    token: String,
    connection: Option<(BufReader<TcpStream>, TcpStream)>,
    next_id: u64,
}

/// Why an exchange with the app failed.
enum ExchangeError {
    /// The app answered with an error; the connection is still good.
    App(String),
    /// The connection broke; the next call reopens it.
    Transport(String),
}

impl Client {
    /// Connects to `addr` and authenticates with `token`.
    pub fn connect(addr: SocketAddr, token: impl Into<String>) -> Result<Self, String> {
        let token = token.into();
        let connection = handshake(addr, &token)?;
        Ok(Client {
            addr,
            token,
            connection: Some(connection),
            next_id: 0,
        })
    }

    /// Connects using the address and token in a connection file record.
    pub fn from_connection(connection: &Connection) -> Result<Self, String> {
        Client::connect(connection.socket_addr()?, connection.token.clone())
    }

    /// The address this client talks to.
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// Sends `method` with `params` and returns its result, or the error the app reported.
    pub fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let mut connection = match self.connection.take() {
            Some(connection) => connection,
            None => handshake(self.addr, &self.token)?,
        };
        self.next_id = self.next_id.wrapping_add(1);
        let request = Request {
            id: self.next_id,
            method: method.to_owned(),
            params,
        };
        match exchange(&mut connection, &request) {
            Ok(value) => {
                self.connection = Some(connection);
                Ok(value)
            }
            Err(ExchangeError::App(message)) => {
                self.connection = Some(connection);
                Err(message)
            }
            Err(ExchangeError::Transport(message)) => Err(message),
        }
    }
}

/// One request and its reply on an open connection.
fn exchange(
    connection: &mut (BufReader<TcpStream>, TcpStream),
    request: &Request,
) -> Result<Value, ExchangeError> {
    let (reader, writer) = connection;
    let line = request.to_line().map_err(ExchangeError::Transport)?;
    writer
        .write_all(line.as_bytes())
        .and_then(|()| writer.flush())
        .map_err(|e| ExchangeError::Transport(format!("cannot send the request: {e}")))?;
    let line = protocol::read_line(reader, MAX_LINE_BYTES)
        .map_err(|e| ExchangeError::Transport(format!("cannot read the reply: {e}")))?
        .ok_or_else(|| ExchangeError::Transport("the app closed the connection".to_owned()))?;
    let reply: Reply = serde_json::from_str(&line)
        .map_err(|e| ExchangeError::Transport(format!("the reply is not valid: {e}")))?;
    if reply.id != request.id {
        return Err(ExchangeError::Transport(format!(
            "the reply is for request {} instead of {}",
            reply.id, request.id
        )));
    }
    if reply.ok {
        return Ok(reply.result);
    }
    Err(ExchangeError::App(match reply.error {
        Some(error) => format!("{} ({})", error.message, error.code),
        None => "the app reported a failure without a reason".to_owned(),
    }))
}

/// Opens a connection and sends the token, returning the stream once it is accepted.
fn handshake(addr: SocketAddr, token: &str) -> Result<(BufReader<TcpStream>, TcpStream), String> {
    let stream = TcpStream::connect_timeout(&addr, CONNECT_TIMEOUT)
        .map_err(|e| format!("cannot reach the app at {addr}: {e}"))?;
    let _ = stream.set_nodelay(true);
    stream
        .set_read_timeout(Some(REPLY_TIMEOUT))
        .map_err(|e| format!("cannot set the connection's timeout: {e}"))?;
    stream
        .set_write_timeout(Some(REPLY_TIMEOUT))
        .map_err(|e| format!("cannot set the connection's timeout: {e}"))?;
    let mut reader = BufReader::new(
        stream
            .try_clone()
            .map_err(|e| format!("cannot use the connection: {e}"))?,
    );
    let mut writer = stream;
    let hello = Hello {
        token: token.to_owned(),
    };
    let mut line =
        serde_json::to_string(&hello).map_err(|e| format!("cannot encode the token: {e}"))?;
    line.push('\n');
    writer
        .write_all(line.as_bytes())
        .and_then(|()| writer.flush())
        .map_err(|e| format!("cannot send the token: {e}"))?;
    let reply = protocol::read_line(&mut reader, protocol::MAX_HELLO_BYTES)
        .map_err(|e| format!("cannot read the greeting: {e}"))?
        .ok_or_else(|| "the app closed the connection".to_owned())?;
    let welcome: Welcome =
        serde_json::from_str(&reply).map_err(|e| format!("the greeting is not valid: {e}"))?;
    if !welcome.ok {
        return Err(welcome
            .message
            .unwrap_or_else(|| "the app refused the connection".to_owned()));
    }
    Ok((reader, writer))
}
