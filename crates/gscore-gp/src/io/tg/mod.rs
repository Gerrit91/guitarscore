//! Reading TuxGuitar 2.x files (`.tg`): a zip archive with `version.txt` and `content.xml`,
//! or the bare `content.xml` (the tests' uncompressed form).
//!
//! GuitarScore addition, reverse-engineered from TuxGuitar's own `TGSongReaderImpl`
//! (studied, not copied; TuxGuitar is LGPL-2.1 and none of its code is taken). The XML
//! holds the song, its channels, the measure headers (time signature, tempo, repeats,
//! section markers, triplet feel), and per track its strings, lyrics and measures with
//! their beats, notes and effects. Everything is mapped into the same song model the
//! Guitar Pro readers build, so the app, the CLI, playback and saving as GP7 work on a
//! TuxGuitar file with no special cases.
//!
//! The format has no field for some Guitar Pro concepts (a bend's kind, a slide's
//! direction, lyrics attached to a beat rather than a track); those are derived from the
//! shape or the surrounding beats, and what cannot be represented is reported by the
//! normal save comparison rather than silently invented.

use std::io::Read as _;

use xml::*;

use crate::io::{GpError, GpResult, Song};

use crate::io::primitive::{clamp_i16, low_i8, low_i16, low_u8, low_u16};
use crate::model::*;

/// The largest `content.xml` accepted (far above a real one; bounds a zip bomb).
const MAX_CONTENT_BYTES: usize = 128 * 1024 * 1024;
/// The version file's prefix (`TuxGuitar_file_format 2.0`).
const VERSION_PREFIX: &str = "TuxGuitar_file_format ";
/// The format version this reader understands (only the major part gates it).
const FORMAT_MAJOR: u32 = 2;

mod model;
#[cfg(test)]
mod tests;
mod track;
mod xml;

impl Song {
    /// Reads a TuxGuitar 2.x file (`.tg` zip or raw `content.xml`).
    ///
    /// A file whose major version is not 2 is refused with an actionable error; unknown
    /// elements and attributes of a compatible (2.x) file are ignored.
    pub fn read_tg(&mut self, data: &[u8]) -> GpResult<()> {
        let xml = content(data)?;
        let file: TgFile = quick_xml::de::from_str(&xml)
            .map_err(|e| GpError::FormatError(format!("TuxGuitar XML: {e}")))?;
        let tg = file
            .song
            .ok_or_else(|| GpError::FormatError("TuxGuitar file has no <TGSong>".to_owned()))?;
        model::fill_song(self, tg);
        Ok(())
    }
}

/// The `content.xml` of `data`, checking the zip's `version.txt` and the XML size.
fn content(data: &[u8]) -> GpResult<String> {
    if data.starts_with(b"PK\x03\x04") {
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(data))
            .map_err(|e| format!("TuxGuitar zip: {e}"))?;
        // TuxGuitar requires exactly its two files; an extra entry makes the archive
        // invalid there too (its own tests have `invalidContent` files that only add one).
        if zip.len() != 2 {
            return Err(format!(
                "a TuxGuitar file holds exactly version.txt and content.xml; this archive has {} entries",
                zip.len()
            )
            .into());
        }
        let version = read_entry(&mut zip, "version.txt")?;
        let version = String::from_utf8_lossy(&version);
        check_version(&version)?;
        let xml = read_entry(&mut zip, "content.xml")?;
        return String::from_utf8(xml)
            .map_err(|e| format!("TuxGuitar content.xml is not UTF-8: {e}").into());
    }
    // The uncompressed form TuxGuitar's own tests use: just the XML document.
    let text = std::str::from_utf8(data).map_err(|e| format!("TuxGuitar XML is not UTF-8: {e}"))?;
    if !text.contains("<TuxGuitarFile") {
        return Err("not a TuxGuitar file (no <TuxGuitarFile>)"
            .to_owned()
            .into());
    }
    Ok(text.to_owned())
}

/// Reads one zip entry, bounded so a hostile archive cannot make us allocate forever.
fn read_entry(zip: &mut zip::ZipArchive<std::io::Cursor<&[u8]>>, name: &str) -> GpResult<Vec<u8>> {
    let entry = zip
        .by_name(name)
        .map_err(|_| format!("TuxGuitar file has no {name}"))?;
    let mut bytes = Vec::new();
    entry
        .take(
            u64::try_from(MAX_CONTENT_BYTES)
                .unwrap_or(u64::MAX)
                .saturating_add(1),
        )
        .read_to_end(&mut bytes)
        .map_err(|e| format!("TuxGuitar {name}: {e}"))?;
    if bytes.len() > MAX_CONTENT_BYTES {
        return Err(format!("TuxGuitar {name} is larger than {MAX_CONTENT_BYTES} bytes").into());
    }
    Ok(bytes)
}

/// Refuses a file from an incompatible major version; a newer 2.x is read (its extra
/// elements are ignored).
fn check_version(version: &str) -> GpResult<()> {
    let line = version.lines().next().unwrap_or_default().trim();
    let Some(rest) = line.strip_prefix(VERSION_PREFIX) else {
        return Err(format!(
            "not a TuxGuitar file (version line {line:?} does not start with {VERSION_PREFIX:?})"
        )
        .into());
    };
    let major = rest
        .split('.')
        .next()
        .and_then(|major| major.trim().parse::<u32>().ok())
        .ok_or_else(|| format!("TuxGuitar file has an unreadable version {line:?}"))?;
    if major < FORMAT_MAJOR {
        return Err(format!(
            "TuxGuitar file format {rest} is older than {FORMAT_MAJOR}.0; \
             open and save it again in TuxGuitar"
        )
        .into());
    }
    if major > FORMAT_MAJOR {
        return Err(format!(
            "TuxGuitar file format {rest} is newer than {FORMAT_MAJOR}.0; \
             open and save it again in a TuxGuitar that writes format {FORMAT_MAJOR}"
        )
        .into());
    }
    Ok(())
}

// ---------------------------------------------------------------------------

/// A TG text element's value (empty when the element is empty).
fn text(value: Option<String>) -> String {
    value.unwrap_or_default()
}

/// A TG color (`R`, `G`, `B` attributes) as the model's `0xRRGGBB`.
fn rgb(r: Option<i32>, g: Option<i32>, b: Option<i32>) -> i32 {
    let red = r.unwrap_or(0).clamp(0, 255);
    let green = g.unwrap_or(0).clamp(0, 255);
    let blue = b.unwrap_or(0).clamp(0, 255);
    (red << 16) | (green << 8) | blue
}

/// A TG tempo is a count of `base` note values per minute; the model counts quarters.
fn quarter_bpm(tempo: &TgTempo) -> i32 {
    let value = tempo.value.unwrap_or(120).max(1);
    let base = tempo.base.unwrap_or(4).clamp(1, 64);
    let mut bpm = value.saturating_mul(4).checked_div(base).unwrap_or(120);
    if tempo.dotted.as_deref() == Some("true") {
        bpm = bpm.saturating_mul(3).checked_div(2).unwrap_or(bpm);
    }
    bpm.clamp(1, 1000)
}

/// A measure's length in ticks (one whole note is `4 * DURATION_QUARTER_TIME`).
fn measure_length(signature: &TimeSignature) -> i64 {
    let denominator = i64::from(signature.denominator.value.max(1));
    i64::from(signature.numerator.max(0))
        .saturating_mul(4)
        .saturating_mul(DURATION_QUARTER_TIME)
        .checked_div(denominator)
        .unwrap_or(0)
}
