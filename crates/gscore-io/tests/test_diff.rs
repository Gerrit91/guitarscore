//! A song compared with itself has no differences (A0 contract, checked on every test
//! song).

#![allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing
)]

use std::path::PathBuf;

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

#[test]
fn a_song_does_not_differ_from_itself_on_every_test_song() {
    for path in basic_files() {
        let bytes = std::fs::read(&path).expect("read test song");
        let song = gscore_io::import_guitar_pro_from_bytes(&bytes)
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()))
            .song;
        let difference = gscore_model::diff(&song, &song);
        assert!(difference.is_empty(), "{}: {difference:#?}", path.display());
    }
}
