//! `guitar_pro_problems` on what Save writes: every test file, and (ignored) a folder of
//! songs outside the repository.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use gscore_gp::Song;
use gscore_gp::guitar_pro_problems;

/// Reads a test file by its extension.
fn read(path: &std::path::Path) -> Option<Song> {
    let bytes = std::fs::read(path).ok()?;
    let mut song = Song::default();
    let read = match path.extension()?.to_str()? {
        "gp3" => song.read_gp3(&bytes),
        "gp4" => song.read_gp4(&bytes),
        "gp5" => song.read_gp5(&bytes),
        "gp" => song.read_gp(&bytes),
        "gpx" => song.read_gpx(&bytes),
        "mid" => song.read_midi(&bytes),
        _ => return None,
    };
    read.ok().map(|()| song)
}

/// The `score.gpif` of `song` saved as `.gp`, as Save writes it (shared).
fn saved_gpif(song: &Song) -> Option<String> {
    let bytes = song.write_gp().ok()?;
    let limits = craft_zip::Limits {
        max_entries: 4096,
        max_total_bytes: 1 << 30,
    };
    let mut archive = craft_zip::Archive::open(&bytes, limits).ok()?;
    let xml = archive.read("Content/score.gpif", u64::MAX).ok()??;
    String::from_utf8(xml).ok()
}

/// Every test file of every format we read, saved as GP7, passes the check.
#[test]
fn every_test_file_saves_as_a_file_guitar_pro_opens() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../testdata/basic");
    let mut checked = 0;
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let Some(song) = read(&path) else {
            continue;
        };
        let xml = saved_gpif(&song).unwrap();
        assert!(xml.len() < song.write_gpif().unwrap().len() || xml.len() < 2_000);
        let problems = guitar_pro_problems(&xml);
        assert!(problems.is_empty(), "{}: {problems:?}", path.display());
        checked += 1;
    }
    assert!(checked >= 20, "only {checked} files checked");
}

/// Runs the check on every file below `GSCORE_GP_CHECK_DIR` (a local collection that is
/// not in the repository) and prints what fails, grouped by problem.
#[test]
#[ignore = "needs GSCORE_GP_CHECK_DIR, a folder of songs"]
#[allow(clippy::print_stdout)]
fn a_folder_of_songs_saves_as_files_guitar_pro_opens() {
    let root = std::env::var("GSCORE_GP_CHECK_DIR").unwrap();
    let mut folders = vec![std::path::PathBuf::from(root)];
    let mut kinds: std::collections::BTreeMap<String, (usize, String)> =
        std::collections::BTreeMap::new();
    let (mut checked, mut failed) = (0_usize, 0_usize);
    while let Some(folder) = folders.pop() {
        let Ok(entries) = std::fs::read_dir(&folder) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                folders.push(path);
                continue;
            }
            let Some(song) = std::panic::catch_unwind(|| read(&path)).ok().flatten() else {
                continue;
            };
            let Some(xml) = saved_gpif(&song) else {
                continue;
            };
            checked += 1;
            let problems = guitar_pro_problems(&xml);
            if !problems.is_empty() {
                failed += 1;
            }
            let mut seen = std::collections::BTreeSet::new();
            for problem in problems {
                let kind: String = problem
                    .chars()
                    .map(|c| if c.is_ascii_digit() { 'N' } else { c })
                    .collect();
                if seen.insert(kind.clone()) {
                    let entry = kinds.entry(kind).or_insert((0, path.display().to_string()));
                    entry.0 += 1;
                }
            }
        }
    }
    println!("{checked} file(s) checked, {failed} with problems");
    for (kind, (files, example)) in &kinds {
        println!("{files:>6} file(s): {kind}  (e.g. {example})");
    }
    assert_eq!(failed, 0);
}

#[test]
fn a_note_without_articulation_or_pitch_is_found() {
    let bytes = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../testdata/basic/multi_staff.gp"
    ));
    let mut song = Song::default();
    song.read_gp(bytes).unwrap();
    let xml = song.write_gpif().unwrap();
    assert_eq!(guitar_pro_problems(&xml), Vec::<String>::new());
    let broken = xml
        .replacen("<InstrumentArticulation>0</InstrumentArticulation>", "", 1)
        .replacen(
            "<Property name=\"ConcertPitch\">",
            "<Property name=\"Other\">",
            1,
        )
        .replacen("<Sounds>", "<Ignored>", 1)
        .replacen("</Sounds>", "</Ignored>", 1);
    let problems = guitar_pro_problems(&broken);
    assert!(
        problems.iter().any(|p| p.contains("no articulation")),
        "{problems:?}"
    );
    assert!(
        problems.iter().any(|p| p.contains("no ConcertPitch")),
        "{problems:?}"
    );
    assert!(
        problems.iter().any(|p| p.contains("no sound")),
        "{problems:?}"
    );
}
