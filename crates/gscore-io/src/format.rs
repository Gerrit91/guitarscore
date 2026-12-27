//! Detecting a Guitar Pro file's format from its first bytes (never from the file name:
//! real-world files often carry the wrong extension).

use std::fmt;

use crate::error::IoError;

/// Header of GP3/GP4/GP5 files, after a one-byte length prefix.
const LEGACY_MAGIC: &[u8] = b"FICHIER GUITAR PRO v";
/// GP7+ files are zip archives.
const ZIP_MAGIC: &[u8] = b"PK\x03\x04";
/// GP6 files are BCFZ (compressed) or BCFS containers.
const GPX_MAGICS: [&[u8]; 2] = [b"BCFZ", b"BCFS"];
/// A Standard MIDI File starts with its header chunk.
const MIDI_MAGIC: &[u8] = b"MThd";

/// A Guitar Pro file format that can be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FileFormat {
    /// Guitar Pro 3 (`.gp3`).
    Gp3,
    /// Guitar Pro 4 (`.gp4`).
    Gp4,
    /// Guitar Pro 5 (`.gp5`).
    Gp5,
    /// Guitar Pro 6 (`.gpx`).
    Gpx,
    /// Guitar Pro 7 and later (`.gp`).
    Gp,
    /// TuxGuitar 2.x (`.tg`), read only.
    Tg,
    /// A Standard MIDI File (`.mid`, `.midi`), read only (M26).
    Midi,
    /// MusicXML (`.musicxml`, `.xml`, or compressed `.mxl`), read only as a song's file; a
    /// score is written with [`crate::export_musicxml`].
    MusicXml,
}

impl FileFormat {
    /// The usual file extension, without the dot.
    pub fn extension(self) -> &'static str {
        match self {
            FileFormat::Gp3 => "gp3",
            FileFormat::Gp4 => "gp4",
            FileFormat::Gp5 => "gp5",
            FileFormat::Gpx => "gpx",
            FileFormat::Gp => "gp",
            FileFormat::Tg => "tg",
            FileFormat::Midi => "mid",
            FileFormat::MusicXml => "musicxml",
        }
    }
}

impl fmt::Display for FileFormat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self {
            FileFormat::Gp3 => "Guitar Pro 3",
            FileFormat::Gp4 => "Guitar Pro 4",
            FileFormat::Gp5 => "Guitar Pro 5",
            FileFormat::Gpx => "Guitar Pro 6",
            FileFormat::Gp => "Guitar Pro 7+",
            FileFormat::Tg => "TuxGuitar 2.x",
            FileFormat::Midi => "Standard MIDI File",
            FileFormat::MusicXml => "MusicXML",
        };
        write!(f, "{name} (.{})", self.extension())
    }
}

/// Whether `bytes` are a `.gp` file GuitarScore wrote (its archive carries GuitarScore's
/// mark). A Guitar Pro save, another format or a broken file is `false`; a panic in the
/// reader is contained and counts as `false` too. A save uses this to back up only a file
/// another program wrote last.
pub fn written_by_guitarscore(bytes: &[u8]) -> bool {
    bytes.starts_with(ZIP_MAGIC)
        && std::panic::catch_unwind(|| gscore_gp::written_by_guitarscore(bytes)).unwrap_or(false)
}

/// Determines the format from the file's first bytes.
pub fn detect_format(bytes: &[u8]) -> Result<FileFormat, IoError> {
    if bytes.starts_with(ZIP_MAGIC) {
        // A TuxGuitar archive holds `version.txt` and `content.xml` at its root; a Guitar
        // Pro archive holds `Content/score.gpif`. The names appear in the zip's central
        // directory, which is enough to tell them apart before opening the archive.
        if contains(bytes, b"content.xml") && contains(bytes, b"version.txt") {
            return Ok(FileFormat::Tg);
        }
        // A compressed MusicXML file says there which of its files is the score.
        if contains(bytes, b"META-INF/container.xml") && !contains(bytes, b"score.gpif") {
            return Ok(FileFormat::MusicXml);
        }
        return Ok(FileFormat::Gp);
    }
    // The uncompressed TuxGuitar form TuxGuitar's own tests use.
    if bytes.contains(&b'<') && contains(bytes, b"<TuxGuitarFile") {
        return Ok(FileFormat::Tg);
    }
    // A Standard MIDI File (M26): its tracks and notes become a song on a guitar.
    if bytes.starts_with(MIDI_MAGIC) {
        return Ok(FileFormat::Midi);
    }
    if gscore_gp::is_musicxml(bytes) {
        return Ok(FileFormat::MusicXml);
    }
    // PowerTab (`ptab` and a two-byte version). Its binary format is not read yet.
    if bytes.starts_with(b"ptab") {
        return Err(IoError::UnsupportedFormat(
            "PowerTab (.ptb) files are not supported yet; open the file in TuxGuitar and save it as .tg"
                .to_owned(),
        ));
    }
    if GPX_MAGICS.iter().any(|magic| bytes.starts_with(magic)) {
        return Ok(FileFormat::Gpx);
    }
    // GP3-5: one length byte, then "FICHIER GUITAR PRO v<major>.<minor>".
    if let Some(header) = bytes.get(1..)
        && let Some(version) = header.strip_prefix(LEGACY_MAGIC)
    {
        return match version.first() {
            Some(b'3') => Ok(FileFormat::Gp3),
            Some(b'4') => Ok(FileFormat::Gp4),
            Some(b'5') => Ok(FileFormat::Gp5),
            _ => Err(IoError::UnsupportedFormat(format!(
                "Guitar Pro version {}",
                String::from_utf8_lossy(version.get(..4).unwrap_or(version))
            ))),
        };
    }
    Err(IoError::UnsupportedFormat(
        "not a Guitar Pro, TuxGuitar, MIDI or MusicXML file (unknown header); supported: .gp3, .gp4, .gp5, .gpx, .gp, .tg, .mid, .musicxml, .mxl".to_owned(),
    ))
}

/// Whether `haystack` contains `needle` (a small, allocation-free search for the zip
/// entry names and the XML root).
fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    needle.is_empty()
        || haystack
            .windows(needle.len())
            .any(|window| window == needle)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn legacy(version: &str) -> Vec<u8> {
        let text = format!("FICHIER GUITAR PRO {version}");
        let mut bytes = vec![u8::try_from(text.len()).unwrap()];
        bytes.extend_from_slice(text.as_bytes());
        bytes.extend_from_slice(&[0; 16]);
        bytes
    }

    #[test]
    fn detects_every_supported_format() {
        let cases = [
            (legacy("v3.00"), FileFormat::Gp3),
            (legacy("v4.06"), FileFormat::Gp4),
            (legacy("v5.10"), FileFormat::Gp5),
            (b"BCFZ\x00\x01".to_vec(), FileFormat::Gpx),
            (b"BCFS\x00\x01".to_vec(), FileFormat::Gpx),
            (b"PK\x03\x04\x14\x00".to_vec(), FileFormat::Gp),
            // A TuxGuitar zip (the entry names appear in its central directory).
            (
                b"PK\x03\x04\x14\x00version.txt\x00content.xml".to_vec(),
                FileFormat::Tg,
            ),
            // TuxGuitar's uncompressed form.
            (
                b"<?xml version=\"1.0\"?><TuxGuitarFile><TGSong/>".to_vec(),
                FileFormat::Tg,
            ),
            // A Standard MIDI File (M26).
            (b"MThd\x00\x00\x00\x06\x00\x00".to_vec(), FileFormat::Midi),
            (
                b"<?xml version=\"1.0\"?><score-partwise version=\"4.0\">".to_vec(),
                FileFormat::MusicXml,
            ),
            (
                b"PK\x03\x04\x14\x00META-INF/container.xml".to_vec(),
                FileFormat::MusicXml,
            ),
        ];
        for (bytes, expected) in cases {
            assert_eq!(detect_format(&bytes).unwrap(), expected);
        }
    }

    #[test]
    fn rejects_unknown_and_unsupported_headers() {
        for bytes in [
            &b""[..],
            b"P",
            b"\x00",
            b"hello world",
            &legacy("v2.21"),
            &legacy("v"),
            // PowerTab is recognized, with its own message.
            b"ptab\x04\x00",
        ] {
            assert!(
                matches!(detect_format(bytes), Err(IoError::UnsupportedFormat(_))),
                "{bytes:?}"
            );
        }
    }

    #[test]
    fn formats_display_name_and_extension() {
        assert_eq!(FileFormat::Gp.to_string(), "Guitar Pro 7+ (.gp)");
        assert_eq!(FileFormat::Gp5.extension(), "gp5");
        assert_eq!(FileFormat::Midi.to_string(), "Standard MIDI File (.mid)");
        assert_eq!(FileFormat::Tg.to_string(), "TuxGuitar 2.x (.tg)");
    }
}
