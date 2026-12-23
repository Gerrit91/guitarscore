//! One voice's music for a paste. Keep the replay data with the command so
//! undo, redo and recovery never depend on the clipboard or source document.

use std::fmt::Write as _;
use std::io::Write as _;
use std::sync::Arc;

use flate2::{Compression, Decompress, FlushDecompress, Status, write::ZlibEncoder};
use gscore_model::{CopiedBeat, MAX_STRINGS};

use crate::EditError;

// Per voice of a single measure. Check both lengths before allocating on replay.
const MAX_BYTES: usize = 2 * 1024 * 1024;
const MAX_BEATS: usize = 4096;

/// Validated music and its versioned journal representation. Clones share both.
#[derive(Clone, Debug)]
pub struct PastedBeats {
    pub(crate) beats: Arc<[CopiedBeat]>,
    pub(crate) encoded: Arc<str>,
}

impl PartialEq for PastedBeats {
    fn eq(&self, other: &Self) -> bool {
        self.encoded == other.encoded
    }
}

impl Eq for PastedBeats {}

impl PastedBeats {
    pub(crate) fn new(beats: &[CopiedBeat], texts: bool) -> Result<Self, EditError> {
        if beats.is_empty() || beats.len() > MAX_BEATS {
            return Err(EditError::Unsupported(
                "Paste a smaller range of beats".into(),
            ));
        }
        let mut beats = beats.to_vec();
        for beat in &mut beats {
            beat.validate(MAX_STRINGS)?;
            if !texts {
                beat.clear_text();
            }
        }
        let too_large = || EditError::Unsupported("Too much data in one pasted bar".into());
        let mut json = BarBuffer(Vec::new());
        serde_json::to_writer(&mut json, &beats).map_err(|_| too_large())?;
        let json = json.0;
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::fast());
        encoder
            .write_all(&json)
            .map_err(|e| EditError::Unsupported(e.to_string()))?;
        let packed = encoder
            .finish()
            .map_err(|e| EditError::Unsupported(e.to_string()))?;
        if packed.len() > MAX_BYTES {
            return Err(too_large());
        }
        let mut encoded = format!("v1.{}.", json.len());
        for byte in packed {
            write!(encoded, "{byte:02x}").map_err(|_| too_large())?;
        }
        Ok(Self {
            beats: beats.into(),
            encoded: encoded.into(),
        })
    }

    pub(crate) fn parse(text: &str) -> Option<Self> {
        let (size, hex) = text.strip_prefix("v1.")?.split_once('.')?;
        let size = size.parse::<usize>().ok()?;
        if !(1..=MAX_BYTES).contains(&size)
            || hex.len() > MAX_BYTES * 2
            || !hex.len().is_multiple_of(2)
        {
            return None;
        }
        let packed: Vec<u8> = hex
            .as_bytes()
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok())
            .collect::<Option<_>>()?;
        let mut json = vec![0; size];
        let mut decoder = Decompress::new(true);
        let status = decoder
            .decompress(&packed, &mut json, FlushDecompress::Finish)
            .ok()?;
        if status != Status::StreamEnd
            || decoder.total_in() != packed.len() as u64
            || decoder.total_out() != size as u64
        {
            return None;
        }
        let beats: Vec<CopiedBeat> = serde_json::from_slice(&json).ok()?;
        if beats.is_empty() || beats.len() > MAX_BEATS {
            return None;
        }
        for beat in &beats {
            beat.validate(MAX_STRINGS).ok()?;
        }
        Some(Self {
            beats: beats.into(),
            encoded: text.into(),
        })
    }
}

/// Enforce the replay limit during serialization, before any cut is made.
struct BarBuffer(Vec<u8>);

impl std::io::Write for BarBuffer {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        if self.0.len().saturating_add(buf.len()) > MAX_BYTES {
            return Err(std::io::Error::other(
                "copied bar exceeds the journal limit",
            ));
        }
        self.0.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn incomplete_or_oversized_music_is_never_replayed() {
        let song = gscore_model::testing::one_measure().unwrap();
        let beat = song
            .tracks()
            .next()
            .unwrap()
            .measures()
            .next()
            .unwrap()
            .voices()
            .next()
            .unwrap()
            .beats()
            .next()
            .unwrap();
        let music = PastedBeats::new(&[CopiedBeat::from_view(&beat)], true).unwrap();
        let text = music.encoded.as_ref();
        assert_eq!(PastedBeats::parse(text), Some(music.clone()));
        for invalid in [
            "v2.1.00",
            "v1.999999999.00",
            "v1.0.",
            "v1.2.é",
            "v1.1.ab",
            "v1.12.a",
        ] {
            assert!(PastedBeats::parse(invalid).is_none());
        }
        assert!(PastedBeats::parse(&format!("{text}00")).is_none());
        let mut truncated = text.to_owned();
        truncated.pop();
        truncated.pop();
        assert!(PastedBeats::parse(&truncated).is_none());
    }
}
