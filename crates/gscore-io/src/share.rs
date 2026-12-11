//! Share links: a song as one compact URL-fragment payload.
//!
//! The payload is the GPIF XML of a Guitar Pro 7+ save with identical Rhythms, Notes,
//! Beats, Voices and Bars written once, then Brotli-compressed. A link therefore carries
//! the score and GuitarScore's own state in the notes, never a recording or other audio.
//!
//! The first byte says which format the rest is in, so it can change later. Reading caps
//! both the fragment and the decompressed XML: a link is input from a stranger.

use std::io::{Read, Write};

use gscore_model::{Song, interop};

use crate::contain::contain;
use crate::error::IoError;
use crate::format::FileFormat;
use crate::import::Imported;

/// The share format this build writes and reads.
const SHARE_VERSION: u8 = 1;
/// The largest URL fragment accepted: a link longer than this is refused before it is
/// decompressed.
pub const MAX_SHARE_BYTES: usize = 2 * 1024 * 1024;
/// The largest XML a fragment may decompress to. A real band score is far below it.
const MAX_SHARE_XML_BYTES: usize = 64 * 1024 * 1024;

/// The song as a share-link payload (version byte and compressed GPIF XML).
pub fn share_bytes(song: &Song) -> Result<Vec<u8>, IoError> {
    let xml = interop::as_gp(song)
        .write_gpif()
        .map_err(|error| IoError::Share(format!("the song could not be written: {error:?}")))?;
    let shared = gscore_gp::share_identical(&xml, gscore_gp::Sharing::All)
        .map_err(|error| IoError::Share(format!("the song could not be shared: {error}")))?;
    let mut out = Vec::new();
    out.push(SHARE_VERSION);
    {
        let mut compressor = brotli::CompressorWriter::new(&mut out, 4096, 11, 24);
        compressor.write_all(shared.as_bytes()).map_err(|error| {
            IoError::Share(format!("the song could not be compressed: {error}"))
        })?;
        compressor.flush().map_err(|error| {
            IoError::Share(format!("the song could not be compressed: {error}"))
        })?;
    }
    Ok(out)
}

/// Reads a share-link payload back into a song.
pub fn import_shared_bytes(bytes: &[u8]) -> Result<Imported, IoError> {
    if bytes.len() > MAX_SHARE_BYTES {
        return Err(IoError::Share(format!(
            "the link is {} bytes; the limit is {MAX_SHARE_BYTES}",
            bytes.len()
        )));
    }
    let (&version, compressed) = bytes
        .split_first()
        .ok_or_else(|| IoError::Share("the link is empty; it holds no song".to_owned()))?;
    if version != SHARE_VERSION {
        return Err(IoError::Share(format!(
            "the link uses share format {version}, which this build does not know"
        )));
    }
    let mut xml = Vec::new();
    let limit = u64::try_from(MAX_SHARE_XML_BYTES)
        .unwrap_or(u64::MAX)
        .saturating_add(1);
    brotli::Decompressor::new(compressed, 4096)
        .take(limit)
        .read_to_end(&mut xml)
        .map_err(|error| IoError::Share(format!("the link is damaged: {error}")))?;
    if xml.len() > MAX_SHARE_XML_BYTES {
        return Err(IoError::Share(format!(
            "the link unpacks to more than {MAX_SHARE_XML_BYTES} bytes"
        )));
    }
    let xml = std::str::from_utf8(&xml)
        .map_err(|error| IoError::Share(format!("the link is not UTF-8: {error}")))?;
    let gp_song = contain(FileFormat::Gp, "shared-song parser", || {
        let mut song = gscore_gp::Song::default();
        song.read_gpif_xml(xml).map(|()| song)
    })?;
    let song = interop::from_gp(gp_song).map_err(IoError::InvalidSong)?;
    log::info!(
        target: "gscore_io::share",
        "read a shared song: {} track(s), {} measure(s)",
        song.track_count(),
        song.measure_count()
    );
    Ok(Imported {
        song,
        format: FileFormat::Gp,
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use gscore_model::differences;

    use super::*;
    use crate::import_guitar_pro_from_bytes;

    fn test_song() -> Song {
        let bytes = include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../testdata/basic/note_lengths.gp"
        ));
        import_guitar_pro_from_bytes(bytes).unwrap().song
    }

    #[test]
    fn a_song_round_trips_through_a_share_link() {
        let song = test_song();
        let payload = share_bytes(&song).unwrap();
        let read = import_shared_bytes(&payload).unwrap();
        assert!(differences(&song, &read.song).is_empty());
        assert_eq!(read.format, FileFormat::Gp);
    }

    /// The test songs, as their bytes (the core crate opens no files).
    fn test_songs() -> [(&'static str, &'static [u8]); 6] {
        [
            (
                "basic/staff.gp",
                include_bytes!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../../testdata/basic/staff.gp"
                )),
            ),
            (
                "basic/advanced_ornaments.gp",
                include_bytes!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../../testdata/basic/advanced_ornaments.gp"
                )),
            ),
            (
                "basic/note_lengths.gp",
                include_bytes!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../../testdata/basic/note_lengths.gp"
                )),
            ),
            (
                "basic/multi_staff.gp",
                include_bytes!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../../testdata/basic/multi_staff.gp"
                )),
            ),
            (
                "basic/steel_guitar_dadgad.gp",
                include_bytes!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../../testdata/basic/steel_guitar_dadgad.gp"
                )),
            ),
            (
                "basic/ornaments.gp",
                include_bytes!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../../testdata/basic/ornaments.gp"
                )),
            ),
        ]
    }

    #[test]
    fn every_test_song_round_trips_through_a_share_link() {
        for (name, bytes) in test_songs() {
            let song = import_guitar_pro_from_bytes(bytes).unwrap().song;
            let payload = share_bytes(&song).unwrap();
            let read = import_shared_bytes(&payload).unwrap();
            assert!(
                differences(&song, &read.song).is_empty(),
                "{name}: {:?}",
                differences(&song, &read.song)
            );
        }
    }

    /// Without Guitar Pro's own sound data a link is shorter, and it still opens with every
    /// track's instrument and every note (drums included) as the song had them.
    #[test]
    fn a_link_without_guitar_pros_sound_data_keeps_the_instruments_and_notes() {
        let mut saved = 0_usize;
        for (name, bytes) in test_songs() {
            let song = import_guitar_pro_from_bytes(bytes).unwrap().song;
            let lean = song.without_guitar_pro_sound();
            let full = share_bytes(&song).unwrap();
            let short = share_bytes(&lean).unwrap();
            assert!(
                short.len() <= full.len(),
                "{name}: {} <= {}",
                short.len(),
                full.len()
            );
            saved = saved.saturating_add(full.len().saturating_sub(short.len()));
            let read = import_shared_bytes(&short).unwrap().song;
            // The lean song reads back as it was written...
            assert!(
                differences(&lean, &read).is_empty(),
                "{name}: {:?}",
                differences(&lean, &read)
            );
            // ...with the original's instruments...
            assert_eq!(read.track_count(), song.track_count(), "{name}");
            for index in 0..song.track_count() {
                let at = gscore_model::TrackIndex::new(index);
                let sound = |song: &Song| {
                    song.track_sound(at)
                        .map(|sound| (sound.program, sound.percussion, sound.volume, sound.pan))
                };
                assert_eq!(sound(&read), sound(&song), "{name}: track {index}");
            }
            // ...and everything else a reader compares (notes, drums, effects, layout).
            assert!(
                differences(&song, &read).is_empty(),
                "{name}: {:?}",
                differences(&song, &read)
            );
        }
        assert!(
            saved > 0,
            "some test song is shorter without the sound data"
        );
    }

    #[test]
    #[ignore = "prints the link sizes of the test songs"]
    fn share_sizes_of_the_test_songs() {
        for (name, bytes) in test_songs() {
            let song = import_guitar_pro_from_bytes(bytes).unwrap().song;
            let payload = share_bytes(&song).unwrap();
            let lean = share_bytes(&song.without_guitar_pro_sound()).unwrap();
            let drums = (0..song.track_count()).any(|index| {
                song.track_sound(gscore_model::TrackIndex::new(index))
                    .is_some_and(|sound| sound.percussion)
            });
            println!(
                "{name}: {} gp bytes -> {} payload bytes, ~{} link characters; \
                 ~{} without Guitar Pro's sound data{}",
                bytes.len(),
                payload.len(),
                payload.len().saturating_mul(4).div_ceil(3),
                lean.len().saturating_mul(4).div_ceil(3),
                if drums { " (drums)" } else { "" }
            );
        }
    }

    #[test]
    fn a_damaged_or_unknown_link_is_refused() {
        assert!(import_shared_bytes(&[]).is_err());
        assert!(import_shared_bytes(&[SHARE_VERSION]).is_err());
        assert!(import_shared_bytes(&[99, 1, 2, 3]).is_err());
        let mut too_big = vec![SHARE_VERSION];
        too_big.resize(MAX_SHARE_BYTES.saturating_add(1), 0);
        assert!(import_shared_bytes(&too_big).is_err());
    }

    #[test]
    fn the_shared_payload_is_a_small_fraction_of_the_song() {
        let song = test_song();
        let payload = share_bytes(&song).unwrap();
        let gp = crate::export_to_bytes(&song, FileFormat::Gp).unwrap();
        assert!(
            payload.len() < gp.len(),
            "{} bytes shared vs {} bytes as .gp",
            payload.len(),
            gp.len()
        );
    }
}
