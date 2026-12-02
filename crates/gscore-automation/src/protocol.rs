//! The wire format: one JSON object per line, in both directions.
//!
//! A request is `{"id": 1, "method": "app.state", "params": {}}`; a reply is
//! `{"id": 1, "ok": true, "result": {...}}` or
//! `{"id": 1, "ok": false, "error": {"code": "bad-params", "message": "..."}}`.
//! A connection starts with one `{"token": "..."}` line (see [`Hello`]) that the server
//! answers with a [`Welcome`]; no request is accepted before it.
//!
//! Everything read from the socket is treated as hostile: a line is capped at
//! [`MAX_LINE_BYTES`], decoded as UTF-8 only if the cap was not hit, and parsed with
//! serde. A malformed line gets a reply with id 0 (or the id that could be read) and the
//! connection stays open, so one bad request does not hide the next.

use std::io::{BufRead, ErrorKind, Read as _};

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The largest request or reply line, in bytes (including the newline).
pub const MAX_LINE_BYTES: usize = 8 * 1024 * 1024;

/// The largest authentication line: a token is at most a few dozen bytes.
pub const MAX_HELLO_BYTES: usize = 1024;

/// One request from a client.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Request {
    /// The client's number for the request; the reply carries it back.
    pub id: u64,
    /// What to do, as one of the method names in `docs/automation.md`.
    pub method: String,
    /// The method's parameters; `null` and an absent value mean none.
    #[serde(default)]
    pub params: Value,
}

impl Request {
    /// The request as one line (with a newline).
    pub fn to_line(&self) -> Result<String, String> {
        let mut line =
            serde_json::to_string(self).map_err(|e| format!("cannot encode the request: {e}"))?;
        line.push('\n');
        Ok(line)
    }
}

/// A reply to one request.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Reply {
    /// The request's id.
    pub id: u64,
    /// Whether the method ran. On failure `error` says why and `result` is `null`.
    pub ok: bool,
    /// The method's result, on success.
    #[serde(default)]
    pub result: Value,
    /// Why the method could not run, on failure.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<ReplyError>,
}

/// A failure a method reports.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplyError {
    /// A stable short word: `bad-request`, `bad-params`, `no-song`, `unknown-method`,
    /// `busy`, `timeout`, `unsupported` or `failed`.
    pub code: String,
    /// What the caller can do about it.
    pub message: String,
}

impl Reply {
    /// A successful reply.
    pub fn ok(id: u64, result: Value) -> Self {
        Reply {
            id,
            ok: true,
            result,
            error: None,
        }
    }

    /// A failed reply with a `code` and a message for the caller.
    pub fn failed(id: u64, code: impl Into<String>, message: impl Into<String>) -> Self {
        Reply {
            id,
            ok: false,
            result: Value::Null,
            error: Some(ReplyError {
                code: code.into(),
                message: message.into(),
            }),
        }
    }

    /// The reply serialized as one line (with a newline).
    pub fn to_line(&self) -> String {
        let mut line = serde_json::to_string(self).unwrap_or_else(|_| {
            // A `Reply` is plain data; serializing it cannot fail. Keep a valid line
            // anyway rather than panicking if that ever changes.
            format!(
                "{{\"id\":{},\"ok\":false,\"result\":null,\"error\":{{\"code\":\"failed\",\
                 \"message\":\"the reply could not be written\"}}}}",
                self.id
            )
        });
        line.push('\n');
        line
    }
}

/// The first line of a connection: the shared token.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hello {
    /// The token from the connection file (or the app's `--control-token`).
    pub token: String,
}

/// The server's answer to [`Hello`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Welcome {
    /// Whether the token was accepted.
    pub ok: bool,
    /// Why not, or what to know about the connection (the version).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

impl Welcome {
    /// The server's own greeting, naming the app version.
    pub fn accepted(version: &str) -> Self {
        Welcome {
            ok: true,
            message: Some(format!("GuitarScore {version}")),
        }
    }

    /// A refusal; `why` never repeats the token.
    pub fn refused(why: impl Into<String>) -> Self {
        Welcome {
            ok: false,
            message: Some(why.into()),
        }
    }

    /// The greeting as one line (with a newline).
    pub fn to_line(&self) -> String {
        let mut line = match serde_json::to_string(self) {
            Ok(line) => line,
            Err(_) => "{\"ok\":false,\"message\":\"the greeting could not be written\"}".to_owned(),
        };
        line.push('\n');
        line
    }
}

/// Reads one line (without its newline), at most `limit` bytes.
///
/// `Ok(None)` is the end of the stream. A line longer than `limit` is an error and its
/// bytes are left unread, so the caller must close the connection; this is what keeps a
/// client from making the server allocate without bound.
pub fn read_line(reader: &mut impl BufRead, limit: usize) -> std::io::Result<Option<String>> {
    let mut bytes = Vec::new();
    // One byte more than the limit tells a complete line from one that was cut.
    let cap = u64::try_from(limit.saturating_add(1)).unwrap_or(u64::MAX);
    let read = reader.by_ref().take(cap).read_until(b'\n', &mut bytes)?;
    if read == 0 {
        return Ok(None);
    }
    if bytes.len() > limit {
        return Err(std::io::Error::new(
            ErrorKind::InvalidData,
            format!("a line longer than {limit} bytes"),
        ));
    }
    if bytes.last() == Some(&b'\n') {
        bytes.pop();
        if bytes.last() == Some(&b'\r') {
            bytes.pop();
        }
    }
    String::from_utf8(bytes)
        .map(Some)
        .map_err(|_| std::io::Error::new(ErrorKind::InvalidData, "a line that is not UTF-8"))
}

/// The id of a line that is not a valid [`Request`], if it has a readable one: a reply to
/// it can still be matched by the client, which is friendlier than id 0.
pub fn salvaged_id(line: &str) -> u64 {
    serde_json::from_str::<Value>(line)
        .ok()
        .and_then(|value| value.get("id").and_then(Value::as_u64))
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::*;
    use std::io::Cursor;

    #[test]
    fn a_line_is_read_without_its_line_ending() {
        let mut input = Cursor::new(b"{\"a\":1}\r\n{\"b\":2}\n".to_vec());
        assert_eq!(
            read_line(&mut input, 100).unwrap().as_deref(),
            Some("{\"a\":1}")
        );
        assert_eq!(
            read_line(&mut input, 100).unwrap().as_deref(),
            Some("{\"b\":2}")
        );
        assert_eq!(read_line(&mut input, 100).unwrap(), None);
    }

    #[test]
    fn a_line_over_the_limit_is_refused() {
        let mut input = Cursor::new(b"1234567890\n".to_vec());
        assert!(read_line(&mut input, 5).is_err());
    }

    #[test]
    fn a_line_that_is_not_utf8_is_refused() {
        let mut input = Cursor::new(vec![0xff, 0xfe, b'\n']);
        assert!(read_line(&mut input, 100).is_err());
    }

    #[test]
    fn a_stream_without_a_final_newline_still_ends_at_its_end() {
        let mut input = Cursor::new(b"last".to_vec());
        assert_eq!(read_line(&mut input, 100).unwrap().as_deref(), Some("last"));
        assert_eq!(read_line(&mut input, 100).unwrap(), None);
    }

    #[test]
    fn replies_carry_their_result_or_their_error() {
        let ok = Reply::ok(7, serde_json::json!({"playing": false}));
        let line = ok.to_line();
        assert!(line.ends_with('\n'));
        let back: Reply = serde_json::from_str(line.trim_end()).unwrap();
        assert_eq!(back, ok);
        assert!(back.error.is_none());

        let failed = Reply::failed(8, "no-song", "no song is open");
        let back: Reply = serde_json::from_str(failed.to_line().trim_end()).unwrap();
        assert!(!back.ok);
        assert_eq!(back.result, Value::Null);
        assert_eq!(back.error.unwrap().code, "no-song");
    }

    #[test]
    fn a_broken_request_keeps_its_id_when_it_has_one() {
        assert_eq!(salvaged_id("{\"id\": 41, \"method\": 3}"), 41);
        assert_eq!(salvaged_id("not json"), 0);
        assert_eq!(salvaged_id("[1,2,3]"), 0);
    }

    #[test]
    fn a_refusal_does_not_repeat_the_secret() {
        let secret = crate::token::generate();
        let line = Welcome::refused("the control token was not accepted").to_line();
        assert!(line.contains("not accepted"));
        assert!(!line.contains(&secret));
    }
}
