//! Robustness tests for the structured song diff on the test songs.

#![allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing
)]

use std::path::{Path, PathBuf};

use gscore_model::{BarPair, Song, TrackDiff};

fn basic_files() -> Vec<PathBuf> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/basic");
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .expect("testdata/basic exists")
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .filter(|path| {
            path.extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| matches!(ext, "gp" | "gp5" | "gpx"))
        })
        .collect();
    files.sort();
    assert!(!files.is_empty(), "test songs are present");
    files
}

fn read_song(path: &Path) -> Song {
    let bytes = std::fs::read(path).expect("read test song");
    gscore_io::import_guitar_pro_from_bytes(&bytes)
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()))
        .song
}

#[test]
fn a_song_does_not_differ_from_itself_on_every_test_song() {
    for path in basic_files() {
        let song = read_song(&path);
        let difference = gscore_model::diff(&song, &song);
        assert!(difference.is_empty(), "{}: {difference:#?}", path.display());
    }
}

#[test]
fn no_pair_of_test_songs_panics_the_diff() {
    let songs: Vec<(PathBuf, Song)> = basic_files()
        .into_iter()
        .map(|path| {
            let song = read_song(&path);
            (path, song)
        })
        .collect();
    for (a_path, a) in &songs {
        for (b_path, b) in &songs {
            let difference = gscore_model::diff(a, b);
            if a_path == b_path {
                assert!(difference.is_empty(), "{}", a_path.display());
            }
            assert_eq!(difference.track_pairings().len(), difference.tracks.len());
            if a.track_count() > 0 {
                assert!(!difference.track_pairings().is_empty());
            }
        }
    }
}

#[test]
fn gp5_and_gp7_of_the_same_song_differ_only_by_format_caused_things() {
    let pairs = [
        ("advanced_ornaments.gp5", "advanced_ornaments.gp"),
        ("ornaments.gp5", "ornaments.gp"),
        ("staff.gp5", "staff.gp"),
        ("steel_guitar_dadgad.gp5", "steel_guitar_dadgad.gp"),
    ];
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/basic");
    let metadata_fields = [
        "title",
        "subtitle",
        "artist",
        "album",
        "lyricist",
        "composer",
        "copyright",
        "tab author",
        "instructions",
        "notes",
    ];
    let musical_song_fields = ["tempo", "lyrics", "master mix"];
    let format_header_fields = ["fermata", "free time", "double bar", "feel", "directions"];
    let format_track_fields = ["volume", "pan", "short name", "staves", "sounds"];
    for (old_name, new_name) in pairs {
        let old = read_song(&dir.join(old_name));
        let new = read_song(&dir.join(new_name));
        let difference = gscore_model::diff(&old, &new);
        assert_eq!(old.track_count(), new.track_count());
        assert_eq!(old.measure_count(), new.measure_count());
        assert_eq!(difference.track_pairings().len(), old.track_count());
        // The bars stay in place: only Same or Changed pairs at the same index.
        for pair in &difference.bars.0 {
            match *pair {
                BarPair::Same { old, new } | BarPair::Changed { old, new } => {
                    assert_eq!(old, new, "{old_name} vs {new_name}: bars moved: {pair:?}");
                }
                BarPair::Inserted { .. } | BarPair::Removed { .. } => {
                    panic!("{old_name} vs {new_name}: bar inserted or removed: {pair:?}");
                }
            }
        }
        for field in &difference.song {
            assert!(
                !musical_song_fields.contains(&field.what),
                "{old_name} vs {new_name}: format changed musical song field {field:#?}"
            );
            assert!(
                metadata_fields.contains(&field.what),
                "{old_name} vs {new_name}: unexpected song field {field:#?}"
            );
        }
        for header in &difference.headers {
            for field in &header.fields {
                assert!(
                    format_header_fields.contains(&field.what),
                    "{old_name} vs {new_name}: unexpected header field {field:#?}"
                );
            }
        }
        for track in &difference.tracks {
            let TrackDiff::Matched {
                old: old_index,
                new: new_index,
                renamed,
                fields,
                sound_changes,
                bars,
            } = track
            else {
                panic!("{old_name} vs {new_name}: track added or removed: {track:#?}");
            };
            assert_eq!(
                old_index, new_index,
                "{old_name} vs {new_name}: tracks reordered"
            );
            assert!(renamed.is_none(), "{old_name} vs {new_name}: renamed");
            for field in fields {
                assert!(
                    format_track_fields.contains(&field.what),
                    "{old_name} vs {new_name}: unexpected track field {field:#?}"
                );
            }
            assert!(
                sound_changes.is_empty(),
                "{old_name} vs {new_name}: unexpected sound switches: {sound_changes:#?}"
            );
            for bar in bars {
                assert_eq!(
                    bar.old, bar.new,
                    "{old_name} vs {new_name}: bar diff at different indices"
                );
            }
        }
        for summary in &difference.summaries {
            assert!(
                summary.what == "layout" || summary.what == "file metadata",
                "{old_name} vs {new_name}: unexpected summary {summary:#?}"
            );
        }
    }
}
