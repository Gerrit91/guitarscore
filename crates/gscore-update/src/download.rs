//! The one HTTPS request an update makes: the archive, its checksums, and nothing else.
//! Bytes are read in chunks with a hard cap, and the read stops when the window's Cancel
//! is pressed.

use std::io::Read as _;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crate::error::{Error, Result};

/// How long connecting may take.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);
/// How long the server may take to answer before the body starts.
const RESPONSE_TIMEOUT: Duration = Duration::from_secs(60);
/// How long one read may wait for data. There is no limit on the whole download: the
/// archive is large (the SoundFont), so a slow line must still finish; a line that stops
/// sending fails after this, and Cancel stops it any time between reads.
const READ_TIMEOUT: Duration = Duration::from_secs(60);
/// How much of `SHA256SUMS` is read (a few hundred bytes).
pub const MAX_CHECKSUMS_BYTES: u64 = 1024 * 1024;

/// Downloads `url`, refusing more than `max` bytes. `progress` sees the running total, and
/// `cancel` stops the read between chunks.
pub fn fetch(
    url: &str,
    max: u64,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(u64),
) -> Result<Vec<u8>> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_connect(Some(CONNECT_TIMEOUT))
        .timeout_recv_response(Some(RESPONSE_TIMEOUT))
        .timeout_per_read(Some(READ_TIMEOUT))
        .user_agent(format!("GuitarScore/{}", gscore_version::VERSION))
        .build()
        .into();
    let mut response = agent.get(url).call().map_err(map_error)?;
    let mut reader = response.body_mut().as_reader();
    let mut out = Vec::with_capacity(usize::try_from(max.min(8 * 1024 * 1024)).unwrap_or(0));
    let mut chunk = [0_u8; 64 * 1024];
    let mut total = 0_u64;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }
        let read = reader
            .read(&mut chunk)
            .map_err(|error| Error::Network(format!("the download stopped: {error}")))?;
        if read == 0 {
            break;
        }
        total = total.saturating_add(u64::try_from(read).unwrap_or(u64::MAX));
        if total > max {
            return Err(Error::TooLarge { limit: max });
        }
        out.extend_from_slice(chunk.get(..read).unwrap_or_default());
        progress(total);
    }
    Ok(out)
}

/// Downloads a small text file (the checksums) with the same limits.
pub fn fetch_text(url: &str) -> Result<String> {
    let cancel = AtomicBool::new(false);
    let bytes = fetch(url, MAX_CHECKSUMS_BYTES, &cancel, &mut |_| {})?;
    String::from_utf8(bytes).map_err(|_| Error::Network("the checksum file is not text".to_owned()))
}

fn map_error(error: ureq::Error) -> Error {
    match error {
        ureq::Error::StatusCode(404) => {
            Error::Network("the release file is no longer there (HTTP 404)".to_owned())
        }
        ureq::Error::StatusCode(403 | 429) => {
            Error::Network("GitHub refused the download for now; try again later".to_owned())
        }
        other => Error::Network(format!("the download could not be reached ({other})")),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::io::Write as _;
    use std::net::TcpListener;
    use std::sync::Arc;

    use super::*;

    /// A one-request HTTP server on loopback serving `body`.
    fn serve(body: &'static [u8]) -> (String, std::thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut request = [0_u8; 1024];
                let _ = stream.read(&mut request);
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(body);
            }
        });
        (format!("http://127.0.0.1:{port}/file"), handle)
    }

    #[test]
    fn a_download_is_bounded_and_reports_progress() {
        let (url, server) = serve(b"hello");
        let cancel = AtomicBool::new(false);
        let mut seen = Vec::new();
        let bytes = fetch(&url, 10, &cancel, &mut |total| seen.push(total)).unwrap();
        assert_eq!(bytes, b"hello");
        assert_eq!(seen.last().copied(), Some(5));
        server.join().unwrap();
    }

    #[test]
    fn a_download_over_the_cap_is_refused() {
        let (url, server) = serve(b"0123456789");
        let cancel = AtomicBool::new(false);
        assert!(matches!(
            fetch(&url, 4, &cancel, &mut |_| {}),
            Err(Error::TooLarge { limit: 4 })
        ));
        server.join().unwrap();
    }

    #[test]
    fn a_cancelled_download_stops() {
        let (url, server) = serve(b"hello");
        let cancel = Arc::new(AtomicBool::new(true));
        assert!(matches!(
            fetch(&url, 100, &cancel, &mut |_| {}),
            Err(Error::Cancelled)
        ));
        server.join().unwrap();
    }
}
