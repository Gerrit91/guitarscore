//! The score in a file: `.musicxml` and `.xml` are the score itself, `.mxl` is a ZIP archive
//! that says in `META-INF/container.xml` which of its files is the score.

use super::tree::{Element, decoded};
use crate::io::{GpResult, archive};

/// The most bytes a score may have.
const MAX_BYTES: u64 = 100 * 1024 * 1024;

/// The text of the score in `bytes`.
pub(super) fn text(bytes: &[u8]) -> GpResult<String> {
    if !bytes.starts_with(b"PK") {
        if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > MAX_BYTES {
            return Err("MusicXML: the file is too large".into());
        }
        return decoded(bytes);
    }
    let what = "the compressed MusicXML file";
    let mut archive = archive::open(bytes, what)?;
    let container = archive::read(&mut archive, "META-INF/container.xml", 1 << 20, what)?;
    let container = container.ok_or("MusicXML: the compressed file does not name its score")?;
    let container = Element::parse(&decoded(&container)?)?;
    let files = container.child("rootfiles");
    let mut files = files.into_iter().flat_map(|files| files.all("rootfile"));
    // The first is the score; others are its sound or picture.
    let path = files.next().map_or("", |file| file.attribute("full-path"));
    let score = archive::read(&mut archive, path, MAX_BYTES, what)?;
    let score = score.ok_or("MusicXML: the compressed file has no score")?;
    decoded(&score)
}

/// Whether `bytes` look like a MusicXML score that is not compressed.
pub fn is_musicxml(bytes: &[u8]) -> bool {
    let start = bytes.get(..16_384).unwrap_or(bytes);
    // Every second byte of UTF-16 text is 0.
    let start: Vec<u8> = start.iter().copied().filter(|byte| *byte != 0).collect();
    let has = |name: &[u8]| start.windows(name.len()).any(|part| part == name);
    has(b"<score-partwise") || has(b"<score-timewise")
}
