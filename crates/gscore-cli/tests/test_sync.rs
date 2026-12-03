//! `sync`: a song rendered to audio is found in it bar by bar.

#![allow(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
// Integration tests are separate crates and see all of the library's dependencies.
#![allow(unused_crate_dependencies)]

use std::ffi::OsString;
use std::path::PathBuf;

#[test]
fn a_rendered_song_is_found_in_its_own_recording() {
    let song =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/basic/note_lengths.gp");
    let dir = std::env::temp_dir().join(format!("gscore-sync-cli-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let soundfont = dir.join("sine.sf2");
    std::fs::write(&soundfont, gscore_audio::testing::sine_soundfont("Sine")).unwrap();
    let recording = dir.join("song.wav");
    gscore_cli::run_cli([
        OsString::from("wav"),
        song.clone().into_os_string(),
        "--output".into(),
        recording.clone().into_os_string(),
        "--soundfont".into(),
        soundfont.into_os_string(),
    ])
    .unwrap();
    let out = gscore_cli::run_cli([
        OsString::from("sync"),
        song.into_os_string(),
        recording.into_os_string(),
    ])
    .unwrap();
    assert!(out.contains("played bars placed"), "{out}");
    // Rendered as written: bar 1 at the start, every bar about at its written tempo.
    let first = out.lines().nth(1).unwrap();
    assert!(first.starts_with("bar   1"), "{out}");
    for line in out.lines().skip(2) {
        let factor: f64 = line.rsplit('×').next().unwrap().trim().parse().unwrap();
        assert!((factor - 1.0).abs() <= 0.03, "{out}");
    }
    std::fs::remove_dir_all(dir).unwrap();
}
