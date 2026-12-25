//! `gscore-cli diff`: argument forms, exit codes, git/svn compatibility, and the line-diff
//! fallback for files that are not songs.

#![allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing
)]
#![allow(unused_crate_dependencies)]

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

use gscore_cli::{CliError, CliOutput};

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
        "gscore-diff-{name}-{}-{nanos}-{n}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn cli<I>(args: I) -> Result<CliOutput, CliError>
where
    I: IntoIterator<Item = OsString>,
{
    gscore_cli::run_cli_status(args)
}

fn cli_str(args: &[&str]) -> Result<CliOutput, CliError> {
    cli(args.iter().map(OsString::from))
}

fn with_paths(command: &str, paths: &[&Path]) -> Result<CliOutput, CliError> {
    let mut args: Vec<OsString> = vec![command.into()];
    for path in paths {
        args.push(path.as_os_str().to_owned());
    }
    cli(args)
}

fn binary(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_gscore-cli"))
        .args(args)
        .output()
        .expect("run gscore-cli")
}

#[test]
fn plain_form_prints_header_and_no_differences_with_exit_zero() {
    let song = testdata("basic/steel_guitar_dadgad.gp");
    let output = with_paths("diff", &[&song, &song]).unwrap();
    assert_eq!(output.exit_code, 0);
    assert!(output.text.starts_with("--- "), "{}", output.text);
    assert!(output.text.contains("+++ "), "{}", output.text);
    assert!(output.text.contains("No differences."), "{}", output.text);
}

#[test]
fn labels_are_kept_in_headers() {
    let song = testdata("basic/steel_guitar_dadgad.gp");
    let args = vec![
        "diff".into(),
        "-L".into(),
        "old label".into(),
        "-L".into(),
        "new label".into(),
        song.clone().into_os_string(),
        song.into_os_string(),
    ];
    let output = cli(args).unwrap();
    assert!(output.text.contains("--- old label\n"), "{}", output.text);
    assert!(output.text.contains("+++ new label\n"), "{}", output.text);
}

#[test]
fn identical_song_output_matches_the_golden_reference() {
    let song = testdata("basic/steel_guitar_dadgad.gp");
    let args = vec![
        "diff".into(),
        "-L".into(),
        "old.gp".into(),
        "-L".into(),
        "new.gp".into(),
        song.clone().into_os_string(),
        song.into_os_string(),
    ];
    let output = cli(args).unwrap();
    let golden = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden/diff_identical.txt");
    let expected = std::fs::read_to_string(&golden).unwrap();
    assert_eq!(output.text, expected);
}

#[test]
fn svn_diff_cmd_form_accepts_flags_and_ignores_extensions() {
    let dir = temp_dir("svn");
    let old = dir.join("old.txt");
    let new = dir.join("new.txt");
    std::fs::write(&old, "one\ntwo\n").unwrap();
    std::fs::write(&new, "one\nthree\n").unwrap();
    // Subversion runs diff-cmd without the `diff` subcommand.
    let args = vec![
        "-u".into(),
        "-L".into(),
        "base".into(),
        "-L".into(),
        "mine".into(),
        "-x".into(),
        "-w".into(),
        "--extensions".into(),
        "ignored".into(),
        "--unified=3".into(),
        old.into_os_string(),
        new.into_os_string(),
    ];
    let output = cli(args).unwrap();
    assert_eq!(output.exit_code, 1);
    assert!(
        output.text.starts_with("--- base\n+++ mine\n"),
        "{}",
        output.text
    );
    assert!(output.text.contains("-two\n+three\n"), "{}", output.text);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn svn_form_without_color_has_no_ansi_escapes() {
    let old = testdata("basic/steel_guitar_dadgad.gp");
    let new = testdata("basic/steel_guitar_dadgad.gp");
    let args: Vec<OsString> = vec![
        "-u".into(),
        "-L".into(),
        "a".into(),
        "-L".into(),
        "b".into(),
        old.into_os_string(),
        new.into_os_string(),
    ];
    let output = cli(args).unwrap();
    assert!(!output.text.contains('\u{1b}'), "{}", output.text);
}

#[test]
fn git_seven_argument_form_uses_path_labels_and_exits_zero_by_default() {
    let dir = temp_dir("git7");
    let old_file = dir.join("old.txt");
    let new_file = dir.join("new.txt");
    std::fs::write(&old_file, "one\n").unwrap();
    std::fs::write(&new_file, "two\n").unwrap();
    let zero = "0000000000000000000000000000000000000000";
    let args: Vec<OsString> = vec![
        "diff".into(),
        "song.gp".into(),
        old_file.clone().into_os_string(),
        "ce013625030ba8dba906f756967f9e9ca394464a".into(),
        "100644".into(),
        new_file.clone().into_os_string(),
        zero.into(),
        "100644".into(),
    ];
    let output = cli(args).unwrap();
    assert_eq!(output.exit_code, 0, "git treats non-zero as an error");
    assert!(
        output.text.contains("--- song.gp (old)\n"),
        "{}",
        output.text
    );
    assert!(
        output.text.contains("+++ song.gp (new)\n"),
        "{}",
        output.text
    );
    assert!(output.text.contains("-one\n+two\n"), "{}", output.text);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn git_added_and_removed_files_use_dev_null_and_the_empty_blob() {
    let dir = temp_dir("gitadd");
    let added = dir.join("added.txt");
    std::fs::write(&added, "hello\n").unwrap();
    let empty = dir.join("empty.txt");
    std::fs::write(&empty, "").unwrap();
    let args: Vec<OsString> = vec![
        "diff".into(),
        "added.txt".into(),
        "/dev/null".into(),
        ".".into(),
        ".".into(),
        added.clone().into_os_string(),
        "3e757656cf36eca53338e520d134963a44f793f8".into(),
        "100644".into(),
    ];
    let output = cli(args).unwrap();
    assert_eq!(output.exit_code, 0);
    assert!(output.text.contains("+hello\n"), "{}", output.text);
    let args: Vec<OsString> = vec![
        "diff".into(),
        "empty.txt".into(),
        "/dev/null".into(),
        ".".into(),
        ".".into(),
        empty.into_os_string(),
        "e69de29bb2d1d6434b8b29ae775ad8c2e48c5391".into(),
        "100644".into(),
    ];
    let output = cli(args).unwrap();
    assert_eq!(output.exit_code, 0);
    assert_eq!(output.text, "");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn git_one_argument_unmerged_form_is_accepted() {
    let output = cli_str(&["diff", "conflicted.gp"]).unwrap();
    assert_eq!(output.exit_code, 0);
    assert!(
        output.text.contains("Unmerged path: conflicted.gp"),
        "{}",
        output.text
    );
}

#[test]
fn text_fallback_prints_a_unified_diff_with_exit_one() {
    let dir = temp_dir("text");
    let old = dir.join("a.txt");
    let new = dir.join("b.txt");
    std::fs::write(&old, "one\ntwo\n").unwrap();
    std::fs::write(&new, "one\nthree\n").unwrap();
    let output = with_paths("diff", &[&old, &new]).unwrap();
    assert_eq!(output.exit_code, 1);
    assert!(
        output
            .text
            .starts_with(&format!("--- {}\n+++ {}\n", old.display(), new.display())),
        "{}",
        output.text
    );
    assert!(output.text.contains("@@ -1,2 +1,2 @@"), "{}", output.text);
    assert!(output.text.contains("-two\n+three\n"), "{}", output.text);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn text_fallback_against_dev_null_shows_an_added_file() {
    let dir = temp_dir("addtext");
    let new = dir.join("new.txt");
    std::fs::write(&new, "hello\n").unwrap();
    let output = with_paths("diff", &[Path::new("/dev/null"), &new]).unwrap();
    assert_eq!(output.exit_code, 1);
    assert!(output.text.contains("--- /dev/null\n"), "{}", output.text);
    assert!(output.text.contains("+hello\n"), "{}", output.text);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn missing_file_is_an_error_with_exit_two_on_stderr() {
    let dir = temp_dir("missing");
    let old = dir.join("a.txt");
    std::fs::write(&old, "one\n").unwrap();
    let missing = dir.join("missing.txt");
    let err = with_paths("diff", &[&old, &missing]).unwrap_err();
    assert!(matches!(err, CliError::Diff(_)), "{err:?}");
    assert_eq!(err.exit_code(), 2);
    let output = binary(&["diff", old.to_str().unwrap(), missing.to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty(), "{output:?}");
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("cannot read"),
        "{output:?}"
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn binary_files_print_the_gnu_message_and_exit_one() {
    let dir = temp_dir("binary");
    let old = dir.join("a.bin");
    let new = dir.join("b.bin");
    std::fs::write(&old, b"\x00one").unwrap();
    std::fs::write(&new, b"\x00two").unwrap();
    let output = with_paths("diff", &[&old, &new]).unwrap();
    assert_eq!(output.exit_code, 1);
    assert_eq!(
        output.text,
        format!(
            "Binary files {} and {} differ\n",
            old.display(),
            new.display()
        )
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn damaged_guitar_pro_file_is_an_error_not_a_text_diff() {
    let dir = temp_dir("damaged");
    let damaged = dir.join("damaged.gp");
    std::fs::write(&damaged, b"PK\x03\x04broken zip").unwrap();
    let song = testdata("basic/steel_guitar_dadgad.gp");
    let err = with_paths("diff", &[&damaged, &song]).unwrap_err();
    assert!(matches!(err, CliError::Diff(_)), "{err:?}");
    assert_eq!(err.exit_code(), 2);
    let message = err.to_string();
    assert!(message.contains("GuitarPro error"), "{message}");
    assert!(!message.contains("@@"), "{message}");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn color_always_colors_the_text_diff_and_never_does_not() {
    let dir = temp_dir("color");
    let old = dir.join("a.txt");
    let new = dir.join("b.txt");
    std::fs::write(&old, "one\ntwo\n").unwrap();
    std::fs::write(&new, "one\nthree\n").unwrap();
    let old_arg = old.to_string_lossy().into_owned();
    let new_arg = new.to_string_lossy().into_owned();
    let colored = cli_str(&["diff", "--color", "always", &old_arg, &new_arg]).unwrap();
    assert!(
        colored.text.contains("\u{1b}[31m-two\u{1b}[0m"),
        "{}",
        colored.text
    );
    assert!(
        colored.text.contains("\u{1b}[32m+three\u{1b}[0m"),
        "{}",
        colored.text
    );
    let plain = cli_str(&["diff", "--color", "never", &old_arg, &new_arg]).unwrap();
    assert!(!plain.text.contains('\u{1b}'), "{}", plain.text);
    let auto = cli_str(&["diff", "--color", "auto", &old_arg, &new_arg]).unwrap();
    assert!(!auto.text.contains('\u{1b}'), "{}", auto.text);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn binary_diff_exit_codes_0_1_2_match_gnu_diff() {
    let song = testdata("basic/steel_guitar_dadgad.gp");
    let song_arg = song.to_str().unwrap().to_owned();
    let equal = Command::new(env!("CARGO_BIN_EXE_gscore-cli"))
        .args(["diff", &song_arg, &song_arg])
        .output()
        .unwrap();
    assert_eq!(equal.status.code(), Some(0));
    assert!(!equal.stdout.is_empty());
    assert!(equal.stderr.is_empty());
    let dir = temp_dir("exit");
    let old = dir.join("a.txt");
    let new = dir.join("b.txt");
    std::fs::write(&old, "a\n").unwrap();
    std::fs::write(&new, "b\n").unwrap();
    let different = Command::new(env!("CARGO_BIN_EXE_gscore-cli"))
        .args(["diff", old.to_str().unwrap(), new.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(different.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&different.stdout).contains("-a\n+b\n"));
    assert!(different.stderr.is_empty());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_moved_sync_marker_is_shown_by_diff_and_diff_text() {
    let dir = temp_dir("markers");
    let loaded = std::fs::read(testdata("basic/steel_guitar_dadgad.gp")).unwrap();
    let loaded = gscore_io::import_guitar_pro_from_bytes(&loaded).unwrap();
    let save = |name: &str, micros: i64| {
        let mut song = loaded.song.clone();
        let state = format!(
            r#"{{"source":{{"kind":"local","path":"/x/take.wav","name":"take.wav"}},"enabled":true,"points":[{{"measure":0,"media_micros":{micros}}}]}}"#
        );
        let _ = song.set_media_state(Some(state)).unwrap();
        // Saved as the app does.
        let (song, _) = gscore_sound_state::state::for_saving(song);
        let path = dir.join(name);
        let bytes = gscore_io::export_to_bytes(&song, gscore_io::FileFormat::Gp).unwrap();
        std::fs::write(&path, bytes).unwrap();
        path.to_str().unwrap().to_owned()
    };
    let (old, new) = (save("old.gp", 1_000_000), save("new.gp", 61_500_000));
    let diff = binary(&["diff", &old, &new]);
    let text = String::from_utf8(diff.stdout).unwrap();
    assert_eq!(diff.status.code(), Some(1), "{text}");
    let line = "media: sync marker bar 1: 0:01.000 by hand → sync marker bar 1: 1:01.500 by hand";
    assert!(text.contains(line), "{text}");
    let shown = binary(&["diff-text", &new]);
    let text = String::from_utf8(shown.stdout).unwrap();
    assert!(
        text.contains("sync marker bar 1 = 1:01.500 by hand"),
        "{text}"
    );
    let _ = std::fs::remove_dir_all(dir);
}
