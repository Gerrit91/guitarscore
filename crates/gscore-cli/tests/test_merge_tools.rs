//! Integration tests for `gscore-cli merge` and its git merge driver.

#![allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::arithmetic_side_effects
)]

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn testdata(relative: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../testdata")
        .join(relative)
}

fn temp_dir(name: &str) -> PathBuf {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or_default();
    let dir = std::env::temp_dir().join(format!(
        "gscore-merge-tool-{name}-{}-{nanos}-{n}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn gscore() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_gscore-cli"))
}

fn args(list: &[&str]) -> Vec<OsString> {
    list.iter().map(OsString::from).collect()
}

fn run(program: &Path, arguments: &[OsString], cwd: Option<&Path>) -> Output {
    let mut command = Command::new(program);
    command.args(arguments);
    if let Some(cwd) = cwd {
        command.current_dir(cwd);
    }
    command.output().unwrap_or_else(|error| {
        panic!("cannot run {}: {error}", program.display());
    })
}

fn ok(program: &Path, arguments: &[OsString], cwd: Option<&Path>) -> Output {
    let output = run(program, arguments, cwd);
    assert!(
        output.status.success(),
        "{} {:?} failed: {}\n{}",
        program.display(),
        arguments,
        String::from_utf8_lossy(&output.stderr),
        String::from_utf8_lossy(&output.stdout)
    );
    output
}

fn edit(input: &Path, output: &Path, command: &str) {
    ok(
        &gscore(),
        &[
            OsString::from("edit"),
            input.as_os_str().to_owned(),
            OsString::from("-o"),
            output.as_os_str().to_owned(),
            OsString::from("-c"),
            OsString::from(command),
        ],
        None,
    );
}

fn load(path: &Path) -> gscore_model::Song {
    let bytes = std::fs::read(path).unwrap();
    gscore_io::import_guitar_pro_from_bytes(&bytes)
        .unwrap()
        .song
}

fn has_fret(song: &gscore_model::Song, measure: usize, fret: u8) -> bool {
    use gscore_model::TrackIndex;
    let Some(track) = song.track(TrackIndex::new(0)) else {
        return false;
    };
    let Some(measure) = track.measure(gscore_model::MeasureIndex::new(measure)) else {
        return false;
    };
    measure.voices().any(|voice| {
        voice.beats().any(|beat| {
            beat.notes()
                .any(|note| note.fret().map(gscore_model::Fret::get) == Ok(fret))
        })
    })
}

#[test]
fn clean_merge_keeps_both_sides_changes_and_exits_zero() {
    let dir = temp_dir("clean");
    let base = testdata("basic/ornaments.gp");
    let mine = dir.join("mine.gp");
    let theirs = dir.join("theirs.gp");
    let out = dir.join("out.gp");
    edit(
        &base,
        &mine,
        "set_fret track=1 measure=1 beat=1 string=1 fret=5",
    );
    edit(
        &base,
        &theirs,
        "set_fret track=1 measure=3 beat=1 string=1 fret=7",
    );
    let output = run(
        &gscore(),
        &[
            OsString::from("merge"),
            base.as_os_str().to_owned(),
            mine.as_os_str().to_owned(),
            theirs.as_os_str().to_owned(),
            OsString::from("-o"),
            out.as_os_str().to_owned(),
        ],
        None,
    );
    assert_eq!(output.status.code(), Some(0));
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(text.contains("Merged into"), "{text}");
    let song = load(&out);
    assert!(has_fret(&song, 0, 5), "mine's change kept");
    assert!(has_fret(&song, 2, 7), "theirs' change kept");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_conflict_keeps_mine_writes_a_backup_and_exits_one() {
    let dir = temp_dir("conflict");
    let base = testdata("basic/ornaments.gp");
    let mine = dir.join("mine.gp");
    let theirs = dir.join("theirs.gp");
    let out = dir.join("out.gp");
    edit(
        &base,
        &mine,
        "set_fret track=1 measure=1 beat=1 string=1 fret=5",
    );
    edit(
        &base,
        &theirs,
        "set_fret track=1 measure=1 beat=1 string=1 fret=9",
    );
    std::fs::copy(&mine, &out).unwrap();
    let output = run(
        &gscore(),
        &[
            OsString::from("merge"),
            base.as_os_str().to_owned(),
            mine.as_os_str().to_owned(),
            theirs.as_os_str().to_owned(),
            OsString::from("-o"),
            out.as_os_str().to_owned(),
            OsString::from("--path"),
            OsString::from("song.gp"),
        ],
        None,
    );
    assert_eq!(output.status.code(), Some(1));
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(text.contains("Conflicts in song.gp (1)"), "{text}");
    assert!(text.contains("bar 1"), "{text}");
    assert!(text.contains("beat"), "{text}");
    let song = load(&out);
    assert!(has_fret(&song, 0, 5), "mine kept");
    assert!(
        !has_fret(&song, 0, 9),
        "theirs' conflicting fret not chosen"
    );
    let backup = dir.join("out.gp.bak");
    assert!(backup.exists(), "the previous file was backed up");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_missing_input_exits_two() {
    let dir = temp_dir("error");
    let base = testdata("basic/ornaments.gp");
    let mine = dir.join("mine.gp");
    let theirs = dir.join("theirs.gp");
    std::fs::copy(&base, &mine).unwrap();
    std::fs::copy(&base, &theirs).unwrap();
    let out = dir.join("out.gp");
    let output = run(
        &gscore(),
        &[
            OsString::from("merge"),
            dir.join("missing.gp").into_os_string(),
            mine.into_os_string(),
            theirs.into_os_string(),
            OsString::from("-o"),
            out.into_os_string(),
        ],
        None,
    );
    assert_eq!(output.status.code(), Some(2));
    assert!(
        !String::from_utf8_lossy(&output.stderr).is_empty(),
        "the error is reported"
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn git_merge_driver_merges_two_branches_cleanly() {
    let dir = temp_dir("git");
    ok(
        &PathBuf::from("git"),
        &args(&["init", "-q", "-b", "main"]),
        Some(&dir),
    );
    ok(
        &PathBuf::from("git"),
        &args(&["config", "user.email", "test@example.invalid"]),
        Some(&dir),
    );
    ok(
        &PathBuf::from("git"),
        &args(&["config", "user.name", "Test"]),
        Some(&dir),
    );
    ok(
        &PathBuf::from("git"),
        &args(&["config", "merge.gscore.name", "GuitarScore merge driver"]),
        Some(&dir),
    );
    ok(
        &PathBuf::from("git"),
        &args(&[
            "config",
            "merge.gscore.driver",
            &format!(
                "{} merge %O %A %B -o %A --path %P --no-backup",
                gscore().display()
            ),
        ]),
        Some(&dir),
    );
    std::fs::write(dir.join(".gitattributes"), "*.gp merge=gscore\n").unwrap();
    let base = dir.join("song.gp");
    std::fs::copy(testdata("basic/ornaments.gp"), &base).unwrap();
    ok(&PathBuf::from("git"), &args(&["add", "."]), Some(&dir));
    ok(
        &PathBuf::from("git"),
        &args(&["commit", "-q", "-m", "base"]),
        Some(&dir),
    );
    // A branch from the base changes bar 3, main changes bar 1.
    ok(
        &PathBuf::from("git"),
        &args(&["checkout", "-q", "-b", "theirs"]),
        Some(&dir),
    );
    edit(
        &base,
        &base,
        "set_fret track=1 measure=3 beat=1 string=1 fret=7",
    );
    ok(
        &PathBuf::from("git"),
        &args(&["commit", "-q", "-am", "theirs"]),
        Some(&dir),
    );
    ok(
        &PathBuf::from("git"),
        &args(&["checkout", "-q", "main"]),
        Some(&dir),
    );
    edit(
        &base,
        &base,
        "set_fret track=1 measure=1 beat=1 string=1 fret=5",
    );
    ok(
        &PathBuf::from("git"),
        &args(&["commit", "-q", "-am", "mine"]),
        Some(&dir),
    );
    // The edits above backed up the song once; that file is the test's, not the driver's.
    std::fs::remove_file(dir.join("song.gp.bak")).unwrap();
    let merge = run(
        &PathBuf::from("git"),
        &args(&["merge", "--no-edit", "theirs"]),
        Some(&dir),
    );
    assert!(
        merge.status.success(),
        "git merge failed: {}\n{}",
        String::from_utf8_lossy(&merge.stdout),
        String::from_utf8_lossy(&merge.stderr)
    );
    let song = load(&base);
    assert!(has_fret(&song, 0, 5));
    assert!(has_fret(&song, 2, 7));
    // Nothing is left behind beside git's temporary files (no `.merge_file_*.bak`).
    let status = run(
        &PathBuf::from("git"),
        &args(&["status", "--porcelain", "--untracked-files=all"]),
        Some(&dir),
    );
    assert_eq!(String::from_utf8_lossy(&status.stdout), "");
    std::fs::remove_dir_all(dir).unwrap();
}
