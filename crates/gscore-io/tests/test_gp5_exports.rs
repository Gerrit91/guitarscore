//! Guitar Pro 5 exports: every test song exports and reads back whole, and (with a local
//! folder made by `tools/gp5-export-set.sh` and checked in Guitar Pro 7) Guitar Pro reads
//! our exports as we do.
//!
//! The Guitar Pro comparison:
//! `GSCORE_GP5_EXPORT_DIR=<folder> cargo test -p gscore-io --test test_gp5_exports --
//! --ignored --nocapture`

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::print_stdout)]

use std::path::PathBuf;

use gscore_io::{FileFormat, export_to_bytes, import_guitar_pro_from_bytes};

/// The test songs in `testdata/basic`, as Guitar Pro 7 files.
fn test_songs() -> Vec<PathBuf> {
    let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/basic");
    let mut songs: Vec<PathBuf> = std::fs::read_dir(&folder)
        .unwrap()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "gp"))
        .collect();
    songs.sort();
    assert!(!songs.is_empty(), "test songs in {}", folder.display());
    songs
}

/// The beats of each voice of each bar of each track (empty and grace beats left out, and
/// voices without beats: GP5 always has a second voice).
fn beat_counts(song: &gscore_model::Song) -> Vec<usize> {
    song.tracks()
        .flat_map(|track| track.measures().collect::<Vec<_>>())
        .flat_map(|measure| {
            measure
                .voices()
                .map(|voice| {
                    voice
                        .beats()
                        .filter(|beat| {
                            beat.kind() != gscore_model::BeatKind::Empty && !beat.is_grace()
                        })
                        .count()
                })
                .filter(|beats| *beats > 0)
                .collect::<Vec<_>>()
        })
        .collect()
}

/// Every test song exports to GP5, and the export reads back with every track, bar and
/// beat: what GP5 cannot store is lost (and reported by the save), but the file never falls
/// out of step. A drum beat with two notes on one string used to garble every bar after
/// it, and a quarter-note trill refused the whole export.
#[test]
fn every_test_song_exports_to_gp5_and_reads_back_whole() {
    for path in test_songs() {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let song = import_guitar_pro_from_bytes(&std::fs::read(&path).unwrap())
            .unwrap()
            .song;
        let gp5 = export_to_bytes(&song, FileFormat::Gp5)
            .unwrap_or_else(|error| panic!("{name}: not exported: {error}"));
        let back = import_guitar_pro_from_bytes(&gp5)
            .unwrap_or_else(|error| panic!("{name}: the export does not read back: {error}"))
            .song;
        assert_eq!(back.track_count(), song.track_count(), "{name}: tracks");
        assert_eq!(back.measure_count(), song.measure_count(), "{name}: bars");
        // Grace beats aside (GP5 has none: they become grace notes on the next beat), every
        // voice keeps its beats.
        assert_eq!(
            beat_counts(&back),
            beat_counts(&song),
            "{name}: beats per voice"
        );
    }
}

/// How Guitar Pro 7 reads our GP5 exports, against how we read them: the folder holds
/// `<name>.gp5` (ours) and `guitar-pro-saved/<name>.gp` (Guitar Pro 7's save of it, made
/// by hand). Every difference is something Guitar Pro reads otherwise in our export.
#[test]
#[ignore = "needs GSCORE_GP5_EXPORT_DIR, a folder of exports checked in Guitar Pro 7"]
fn guitar_pro_reads_our_gp5_exports_as_we_do() {
    let root = PathBuf::from(std::env::var("GSCORE_GP5_EXPORT_DIR").unwrap());
    let mut names: Vec<String> = std::fs::read_dir(root.join("guitar-pro-saved"))
        .unwrap()
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter_map(|name| name.strip_suffix(".gp").map(str::to_owned))
        .collect();
    names.sort();
    let mut total = 0;
    for name in names {
        let Ok(ours) = std::fs::read(root.join(format!("{name}.gp5"))) else {
            println!("== {name}: no export of ours");
            continue;
        };
        let read = |bytes: &[u8]| import_guitar_pro_from_bytes(bytes).unwrap().song;
        let saved = std::fs::read(root.join("guitar-pro-saved").join(format!("{name}.gp")));
        let guitar_pro = read(&saved.unwrap());
        let differences = gscore_model::differences(&guitar_pro, &read(&ours));
        total += differences.len();
        println!(
            "== {name}: {} difference(s) (Guitar Pro's reading first)",
            differences.len()
        );
        for difference in &differences {
            println!("   {difference}");
        }
    }
    println!("{total} difference(s) in all");
    assert_eq!(total, 0);
}
