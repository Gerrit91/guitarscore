//! Share links: a song as one compact URL-fragment payload.
//!
//! The first byte says which format the rest is in; this build writes format 2 and reads
//! both:
//!
//! 1. The GPIF XML of a Guitar Pro 7+ save with identical Rhythms, Notes, Beats, Voices
//!    and Bars written once, Brotli-compressed.
//! 2. The Guitar Pro song model in a columnar encoding (`share_columns.rs`: every field
//!    a column of like values), Brotli-compressed against a fixed dictionary
//!    (`share_dictionary.bin`); a third to a half of format 1. What a GP7 save works out
//!    again by itself is left out ([`gscore_gp::Song::for_sharing`]).
//!
//! Either way a link carries the score and GuitarScore's own state in the notes, never a
//! recording or other audio, and a format 2 song is saved as a `.gp` file and opened from
//! it, so a link holds a song a file can hold, and opens with all a file opens with.
//! Reading caps the fragment, what it unpacks to and the values it holds: a link is input
//! from a stranger.

use std::io::Read;

use brotli::{Allocator, SliceWrapperMut};

use gscore_model::{Song, interop};

use crate::contain::contain;
use crate::error::IoError;
use crate::format::FileFormat;
use crate::import::Imported;

/// The share format this build writes.
const SHARE_VERSION: u8 = 2;
/// The GPIF share format of the first links, still read.
const SHARE_VERSION_GPIF: u8 = 1;
/// The largest URL fragment accepted: a link longer than this is refused before it is
/// decompressed.
pub const MAX_SHARE_BYTES: usize = 2 * 1024 * 1024;
/// Format 2's Brotli dictionary: text a link is likely to hold, which the compressed song
/// refers to instead of carrying it. Made once (2026-12-11) from files in the repository:
/// the columnar body of `testdata/basic/multi_staff.gp`, the Guitar Pro sound data of the
/// test songs in `testdata/basic`, the writer's drum kit set and Guitar Pro 7's default page
/// templates. **Never change it**: every format 2 link decodes against these bytes
/// (`the_share_dictionary_never_changes`); a better dictionary is a new format.
const SHARE_DICTIONARY: &[u8] = include_bytes!("share_dictionary.bin");

/// The most a fragment may decompress to. A real band score is far below it (format 1:
/// under 1 MiB of XML; format 2: under 2 MiB).
const MAX_SHARE_UNPACKED_BYTES: usize = 64 * 1024 * 1024;

/// The song as a share-link payload (version byte and the compressed song, format 2).
pub fn share_bytes(song: &Song) -> Result<Vec<u8>, IoError> {
    let gp = interop::as_gp(song).for_sharing();
    let body = crate::share_columns::encode(&gp)
        .map_err(|error| IoError::Share(format!("the song could not be written: {error}")))?;
    let mut out = vec![SHARE_VERSION];
    let params = brotli::enc::BrotliEncoderParams {
        quality: 11,
        lgwin: 24,
        ..Default::default()
    };
    let mut input = [0_u8; 4096];
    let mut output = [0_u8; 4096];
    let mut no_callback =
        |_: &mut brotli::interface::PredictionModeContextMap<brotli::InputReferenceMut>,
         _: &mut [brotli::interface::StaticCommand],
         _: brotli::InputPair,
         _: &mut brotli::enc::StandardAlloc| ();
    let mut reader = body.as_slice();
    brotli::enc::BrotliCompressCustomIoCustomDict(
        &mut brotli::IoReaderWrapper(&mut reader),
        &mut brotli::IoWriterWrapper(&mut out),
        &mut input,
        &mut output,
        &params,
        brotli::enc::StandardAlloc::default(),
        &mut no_callback,
        SHARE_DICTIONARY,
        std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "the song ended early"),
    )
    .map_err(|error| IoError::Share(format!("the song could not be compressed: {error}")))?;
    Ok(out)
}

/// The song as a format 1 payload (compressed GPIF XML), as the first links were.
#[cfg(test)]
fn share_bytes_gpif(song: &Song) -> Result<Vec<u8>, IoError> {
    use std::io::Write;
    let xml = interop::as_gp(song)
        .write_gpif()
        .map_err(|error| IoError::Share(format!("the song could not be written: {error:?}")))?;
    let shared = gscore_gp::share_identical(&xml, gscore_gp::Sharing::All)
        .map_err(|error| IoError::Share(format!("the song could not be shared: {error}")))?;
    let mut out = vec![SHARE_VERSION_GPIF];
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
    if version != SHARE_VERSION && version != SHARE_VERSION_GPIF {
        return Err(IoError::Share(format!(
            "the link uses share format {version}, which this build does not know"
        )));
    }
    let mut body = Vec::new();
    let limit = u64::try_from(MAX_SHARE_UNPACKED_BYTES)
        .unwrap_or(u64::MAX)
        .saturating_add(1);
    let read = if version == SHARE_VERSION_GPIF {
        brotli::Decompressor::new(compressed, 4096)
            .take(limit)
            .read_to_end(&mut body)
    } else {
        let mut dictionary =
            brotli::enc::StandardAlloc::default().alloc_cell(SHARE_DICTIONARY.len());
        dictionary.slice_mut().copy_from_slice(SHARE_DICTIONARY);
        brotli::Decompressor::new_with_custom_dict(compressed, 4096, dictionary)
            .take(limit)
            .read_to_end(&mut body)
    };
    read.map_err(|error| IoError::Share(format!("the link is damaged: {error}")))?;
    if body.len() > MAX_SHARE_UNPACKED_BYTES {
        return Err(IoError::Share(format!(
            "the link unpacks to more than {MAX_SHARE_UNPACKED_BYTES} bytes"
        )));
    }
    let gp_song = if version == SHARE_VERSION_GPIF {
        let xml = String::from_utf8(body)
            .map_err(|error| IoError::Share(format!("the link is not UTF-8: {error}")))?;
        contain(FileFormat::Gp, "shared-song parser", || {
            let mut song = gscore_gp::Song::default();
            song.read_gpif_xml(&xml).map(|()| song)
        })?
    } else {
        // The decoded model is not trusted as it is: it is saved as a `.gp` file and that
        // is opened, so the song holds only what the reader makes, and all that it makes.
        let gp_song = contain(FileFormat::Gp, "shared-song decoder", || {
            crate::share_columns::decode::<gscore_gp::Song>(&body)
        })?;
        let file = contain(FileFormat::Gp, "shared-song writer", move || {
            let mut gp_song = gp_song;
            gp_song.import_mix_tables();
            gp_song.take_shared_page_lines();
            gp_song.write_gp()
        })?;
        contain(FileFormat::Gp, "shared-song parser", || {
            let mut song = gscore_gp::Song::default();
            song.read_gp(&file).map(|()| song)
        })?
    };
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

    /// A link is read as a file is: the parts of Guitar Pro's file kept as written (each
    /// track's sounds, mixer strip and playback settings) arrive, and with the strip the
    /// volume and pan changes within the song.
    #[test]
    fn a_link_opens_with_all_a_saved_file_opens_with() {
        for (name, bytes) in test_songs() {
            let song = import_guitar_pro_from_bytes(bytes).unwrap().song;
            let file = interop::as_gp(&song).write_gp().unwrap();
            let saved = import_guitar_pro_from_bytes(&file).unwrap().song;
            let linked = import_shared_bytes(&share_bytes(&song).unwrap())
                .unwrap()
                .song;
            assert_eq!(
                gscore_model::settings_differences(&saved, &linked),
                [],
                "{name}"
            );
            let kept = |song: &Song| -> Vec<_> {
                let tracks = interop::as_gp(song).tracks.iter();
                tracks
                    .map(|track| {
                        (
                            track.gpif_sounds.clone(),
                            track.gpif_audio_engine.clone(),
                            track.gpif_playback.clone(),
                            track.gpif_channel_strip.clone(),
                            (track.visible, track.layout_second),
                            track
                                .measures
                                .iter()
                                .map(|bar| bar.mix_points.clone())
                                .collect::<Vec<_>>(),
                        )
                    })
                    .collect()
            };
            assert_eq!(kept(&linked), kept(&saved), "{name}");
        }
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
            // (`multi_staff.gp` as it is, is in the dictionary: its link is nearly empty.)
            if name != "basic/multi_staff.gp" {
                assert!(
                    short.len() <= full.len(),
                    "{name}: {} <= {}",
                    short.len(),
                    full.len()
                );
            }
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
        assert!(import_shared_bytes(&[SHARE_VERSION_GPIF]).is_err());
        assert!(import_shared_bytes(&[99, 1, 2, 3]).is_err());
        let mut too_big = vec![SHARE_VERSION];
        too_big.resize(MAX_SHARE_BYTES.saturating_add(1), 0);
        assert!(import_shared_bytes(&too_big).is_err());
    }

    /// Links made before format 2 still open: format 1 payloads of three test songs,
    /// written by the build that made them, read back as the songs.
    #[test]
    fn a_format_1_link_still_opens() {
        let goldens: [(&str, &[u8], &[u8]); 3] = [
            (
                "note_lengths",
                include_bytes!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../../testdata/basic/note_lengths.gp"
                )),
                include_bytes!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../../testdata/share/note_lengths.v1"
                )),
            ),
            (
                "multi_staff",
                include_bytes!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../../testdata/basic/multi_staff.gp"
                )),
                include_bytes!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../../testdata/share/multi_staff.v1"
                )),
            ),
            (
                "advanced_ornaments",
                include_bytes!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../../testdata/basic/advanced_ornaments.gp"
                )),
                include_bytes!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../../testdata/share/advanced_ornaments.v1"
                )),
            ),
        ];
        for (name, gp, link) in goldens {
            assert_eq!(link.first(), Some(&SHARE_VERSION_GPIF), "{name}");
            let song = import_guitar_pro_from_bytes(gp).unwrap().song;
            let read = import_shared_bytes(link).unwrap().song;
            assert!(
                differences(&song, &read).is_empty(),
                "{name}: {:?}",
                differences(&song, &read)
            );
            // The format 1 writer, kept for this test, still agrees with the golden.
            let again = import_shared_bytes(&share_bytes_gpif(&song).unwrap())
                .unwrap()
                .song;
            assert!(differences(&song, &again).is_empty(), "{name}");
        }
    }

    /// Format 2 links made by this build keep opening in later builds: payloads of three
    /// test songs, written when format 2 was made, read back as the songs. A model change
    /// that breaks one breaks links people have sent.
    #[test]
    fn a_format_2_link_from_the_first_build_still_opens() {
        let goldens: [(&str, &[u8], &[u8]); 3] = [
            (
                "note_lengths",
                include_bytes!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../../testdata/basic/note_lengths.gp"
                )),
                include_bytes!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../../testdata/share/note_lengths.v2"
                )),
            ),
            (
                "multi_staff",
                include_bytes!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../../testdata/basic/multi_staff.gp"
                )),
                include_bytes!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../../testdata/share/multi_staff.v2"
                )),
            ),
            (
                "advanced_ornaments",
                include_bytes!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../../testdata/basic/advanced_ornaments.gp"
                )),
                include_bytes!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../../testdata/share/advanced_ornaments.v2"
                )),
            ),
        ];
        for (name, gp, link) in goldens {
            assert_eq!(link.first(), Some(&SHARE_VERSION), "{name}");
            let song = import_guitar_pro_from_bytes(gp).unwrap().song;
            let read = import_shared_bytes(link).unwrap().song;
            assert!(
                differences(&song, &read).is_empty(),
                "{name}: {:?}",
                differences(&song, &read)
            );
            // A link made before the flag existed shows its tracks.
            assert!(read.tracks().all(|track| track.is_visible()), "{name}");
        }
    }

    /// Format 2 is shorter than format 1 for every test song.
    #[test]
    fn a_format_2_link_is_shorter_than_a_format_1_link() {
        for (name, bytes) in test_songs() {
            let song = import_guitar_pro_from_bytes(bytes).unwrap().song;
            let new = share_bytes(&song).unwrap().len();
            let old = share_bytes_gpif(&song).unwrap().len();
            assert!(new < old, "{name}: {new} bytes, format 1 {old}");
        }
    }

    /// Every stream a test song writes has a number in the name table: a model change
    /// that adds a field fails here with the names to append to `share_keys.rs`.
    #[test]
    fn every_test_songs_stream_has_a_number() {
        let mut missing = std::collections::BTreeSet::new();
        for (_, bytes) in test_songs() {
            let song = import_guitar_pro_from_bytes(bytes).unwrap().song;
            let gp = interop::as_gp(&song).for_sharing();
            for key in crate::share_columns::keys_of(&gp).unwrap() {
                if !crate::share_keys::KNOWN_KEYS.contains(&key.as_str()) {
                    let _ = missing.insert(key);
                }
            }
        }
        assert!(missing.is_empty(), "append to KNOWN_KEYS: {missing:#?}");
    }

    /// What only some of a track's sounds have comes back on those sounds. Fields left out
    /// when empty made such a link impossible to open: the format reads them by position.
    #[test]
    fn what_only_one_sound_has_comes_back_on_it() {
        let bytes = include_bytes!("../../../testdata/basic/advanced_ornaments.gp");
        let song = import_guitar_pro_from_bytes(bytes).unwrap().song;
        let mut gp = interop::as_gp(&song).clone();
        let sound = |name: &str| gscore_gp::SoundEntry {
            name: name.to_owned(),
            ..Default::default()
        };
        let mut renamed = sound("Lead");
        renamed.rename("Solo".to_owned());
        renamed.role = Some("User".to_owned());
        renamed.program = Some(30);
        gp.tracks[0].sound_entries = vec![sound("Clean"), renamed, sound("Crunch")];
        let link = share_bytes(&interop::from_gp(gp.clone()).unwrap()).unwrap();
        let back = import_shared_bytes(&link).unwrap().song;
        let sounds = &interop::as_gp(&back).tracks[0].sound_entries;
        let names: Vec<_> = sounds.iter().map(|sound| sound.name.as_str()).collect();
        assert_eq!(names, ["Clean", "Solo", "Crunch"]);
        assert_eq!(sounds[1].role.as_deref(), Some("User"));
        assert_eq!(sounds[1].program, Some(30));
        // The others got the track's own program, not the one of the sound beside them.
        assert_ne!(sounds[0].program, Some(30));
        assert_ne!(sounds[2].program, Some(30));
    }

    /// The tie and hammer-on ends a file leaves unmarked, which few notes have, come back on
    /// their own notes.
    #[test]
    fn unmarked_ends_come_back_on_their_notes() {
        let bytes = include_bytes!("../../../testdata/basic/advanced_ornaments.gp");
        let song = import_guitar_pro_from_bytes(bytes).unwrap().song;
        let mut gp = interop::as_gp(&song).clone();
        let mut notes: Vec<_> = gp.tracks[0]
            .measures
            .iter_mut()
            .flat_map(|measure| &mut measure.voices)
            .flat_map(|voice| &mut voice.beats)
            .flat_map(|beat| &mut beat.notes)
            .collect();
        // The last tie loses its origin mark, and the last hammer-on its destination's.
        let tie = notes.iter().rposition(|note| note.tie_origin).unwrap();
        let fret = notes[tie].value;
        notes[tie].tie_origin = false;
        notes[tie].tie_unmarked = Some(gscore_gp::UnmarkedEnd { fret, next: fret });
        let hammer = notes.iter().rposition(|note| note.effect.hammer).unwrap();
        let next = notes[hammer + 1].value;
        let fret = notes[hammer].value;
        notes[hammer].effect.hammer_unmarked = Some(gscore_gp::UnmarkedEnd { fret, next });
        let ends = |gp: &gscore_gp::Song| -> Vec<_> {
            gp.tracks[0]
                .measures
                .iter()
                .flat_map(|measure| &measure.voices)
                .flat_map(|voice| &voice.beats)
                .flat_map(|beat| &beat.notes)
                .map(|note| (note.tie_unmarked, note.effect.hammer_unmarked))
                .collect()
        };
        let link = share_bytes(&interop::from_gp(gp.clone()).unwrap()).unwrap();
        let back = import_shared_bytes(&link).unwrap().song;
        assert_eq!(ends(interop::as_gp(&back)), ends(&gp));
    }

    /// A format 2 payload around `body`, as [`share_bytes`] compresses it.
    fn with_body(body: &[u8]) -> Vec<u8> {
        let params = brotli::enc::BrotliEncoderParams {
            quality: 5,
            ..Default::default()
        };
        let mut out = vec![SHARE_VERSION];
        let mut no_callback =
            |_: &mut brotli::interface::PredictionModeContextMap<brotli::InputReferenceMut>,
             _: &mut [brotli::interface::StaticCommand],
             _: brotli::InputPair,
             _: &mut brotli::enc::StandardAlloc| ();
        let mut reader = body;
        brotli::enc::BrotliCompressCustomIoCustomDict(
            &mut brotli::IoReaderWrapper(&mut reader),
            &mut brotli::IoWriterWrapper(&mut out),
            &mut [0_u8; 4096],
            &mut [0_u8; 4096],
            &params,
            brotli::enc::StandardAlloc::default(),
            &mut no_callback,
            SHARE_DICTIONARY,
            std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "eof"),
        )
        .unwrap();
        out
    }

    /// Every format 2 link decodes against the dictionary's bytes: they never change.
    #[test]
    fn the_share_dictionary_never_changes() {
        // FNV-1a over the bytes, so no hashing crate is needed.
        let hash = SHARE_DICTIONARY
            .iter()
            .fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
                (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
            });
        assert_eq!(
            (SHARE_DICTIONARY.len(), hash),
            (170_802, 0x4d93_3742_e453_bd1f)
        );
    }

    /// A format 2 link with damaged bytes is refused or opens as some song; it never
    /// panics (a panic would show in the error) and never opens a song a file could not.
    #[test]
    fn a_damaged_format_2_link_is_refused_without_a_panic() {
        let song = test_song();
        let gp = interop::as_gp(&song).for_sharing();
        let body = crate::share_columns::encode(&gp).unwrap();
        // A small fixed-seed generator: the same damage on every run.
        let mut state = 0x2545_f491_4f6c_dd1d_u64;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        for _ in 0..300 {
            let mut damaged = body.clone();
            for _ in 0..1 + next() % 4 {
                let at = usize::try_from(next() % damaged.len() as u64).unwrap();
                damaged[at] = (next() & 0xff) as u8;
            }
            let payload = with_body(&damaged);
            if let Err(error) = import_shared_bytes(&payload) {
                assert!(!error.to_string().contains("panicked"), "{error}");
            }
        }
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
