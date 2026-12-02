//! A local JSON control channel for driving a running GuitarScore from tests and agents
//! (M26): open a song, move the cursor, play and stop, read the state and the meters, take
//! a screenshot and render the audio of a bar range.
//!
//! The channel is native only and listens only when the app was started with `--control`;
//! there is no listener by default and release builds refuse the flag. It is loopback TCP
//! with a shared token (docs/automation.md).
//!
//! Modules:
//! - [`protocol`]: the JSON-lines request and reply types and a bounded line reader.
//! - [`server`]: the listener, the token handshake and one thread per connection. The app
//!   drains [`server::Link::try_recv`] between frames and answers each request.
//! - [`client`]: the matching client, for tests and `gscore-cli`.
//! - [`connection`]: the file a running app leaves so tools can find its port and token.
//! - [`token`]: the shared secret.
//! - [`png`], [`wav`]: the two small encoders the channel needs, written here so the
//!   channel adds no codec dependency.
//!
//! Nothing here panics on hostile input: every length is capped, every offset checked, and
//! the transport turns faults into errors. A client that hangs or sends nonsense only ends
//! its own connection.

#![warn(clippy::arithmetic_side_effects)]

pub mod client;
pub mod connection;
pub mod png;
pub mod protocol;
pub mod server;
pub mod token;
pub mod wav;

pub use client::Client;
pub use connection::Connection;
pub use protocol::{Reply, ReplyError, Request};
pub use server::{Inbound, Link};
