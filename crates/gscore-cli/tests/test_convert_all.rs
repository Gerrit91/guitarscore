//! `gscore-cli convert-all`: a folder of files to one format, skipping existing outputs
//! and name clashes, keeping bad files from stopping the rest, and never overwriting or
//! changing the inputs.

#![allow(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
#![allow(unused_crate_dependencies)]

use std::ffi::OsString;
use std::path::{Path, PathBuf};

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
        "gscore-convert-all-{name}-{}-{nanos}-{n}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn convert_all(
    folder: &Path,
    output: &Path,
    extra: &[&str],
) -> Result<String, gscore_cli::CliError> {
    let mut args: Vec<OsString> = vec![
        "convert-all".into(),
        folder.into(),
        "--to".into(),
        "gp".into(),
        "-o".into(),
        output.into(),
    ];
    args.extend(extra.iter().map(OsString::from));
    gscore_cli::run_cli(args)
}

fn copy(input: &str, output: &Path) {
    std::fs::copy(testdata(input), output).unwrap();
}

#[test]
fn a_broken_file_fails_alone_and_a_foreign_file_is_ignored() {
    let dir = temp_dir("mixed");
    let folder = dir.join("in");
    let output = dir.join("out");
    std::fs::create_dir_all(&folder).unwrap();
    copy("corrupt/example.gp5", &folder.join("a_broken.gp5"));
    copy("basic/steel_guitar_dadgad.gp5", &folder.join("z_good.gp5"));
    std::fs::write(folder.join("notes.txt"), b"not a song").unwrap();
    let before = |name: &str| std::fs::read(folder.join(name)).unwrap();
    let inputs = [
        ("a_broken.gp5", before("a_broken.gp5")),
        ("z_good.gp5", before("z_good.gp5")),
        ("notes.txt", before("notes.txt")),
    ];

    let error = convert_all(&folder, &output, &[]).unwrap_err();
    assert_eq!(error.exit_code(), 1);
    let report = error.to_string();
    assert!(
        report.contains("Failed ") && report.contains("a_broken.gp5"),
        "{report}"
    );
    assert!(
        report.contains("Converted ") && report.contains("z_good.gp5"),
        "{report}"
    );
    assert!(
        report.contains("Converted 1, skipped 0, failed 1."),
        "{report}"
    );
    assert!(!report.contains("notes.txt"), "{report}");
    assert!(output.join("z_good.gp").is_file());
    assert!(!output.join("a_broken.gp").exists());
    assert!(!output.join("notes.gp").exists());
    for (name, bytes) in inputs {
        assert_eq!(std::fs::read(folder.join(name)).unwrap(), bytes, "{name}");
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_second_input_with_the_same_output_name_is_skipped() {
    let dir = temp_dir("clash");
    let folder = dir.join("in");
    let output = dir.join("out");
    std::fs::create_dir_all(&folder).unwrap();
    copy("basic/steel_guitar_dadgad.gp5", &folder.join("a.gp4"));
    copy("basic/steel_guitar_dadgad.gp5", &folder.join("a.gp5"));
    let before = std::fs::read(folder.join("a.gp5")).unwrap();

    let report = convert_all(&folder, &output, &[]).unwrap();
    assert!(
        report.contains("Converted ") && report.contains("a.gp4"),
        "{report}"
    );
    assert!(
        report.contains("Skipped ") && report.contains("a.gp5"),
        "{report}"
    );
    assert!(report.contains("already made from"), "{report}");
    assert!(
        report.contains("Converted 1, skipped 1, failed 0."),
        "{report}"
    );
    assert!(output.join("a.gp").is_file());
    assert_eq!(std::fs::read(folder.join("a.gp5")).unwrap(), before);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_broken_file_does_not_take_the_name_of_a_good_one() {
    let dir = temp_dir("broken-clash");
    let folder = dir.join("in");
    let output = dir.join("out");
    std::fs::create_dir_all(&folder).unwrap();
    copy("corrupt/example.gp5", &folder.join("a.gp4"));
    copy("basic/steel_guitar_dadgad.gp5", &folder.join("a.gp5"));

    let report = convert_all(&folder, &output, &[]).unwrap_err().to_string();
    assert!(
        report.contains("Converted 1, skipped 0, failed 1."),
        "{report}"
    );
    assert!(output.join("a.gp").is_file());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn what_a_format_does_not_keep_is_listed_for_each_file() {
    let dir = temp_dir("losses");
    let folder = dir.join("in");
    std::fs::create_dir_all(&folder).unwrap();
    let song = folder.join("song.gp");
    copy("basic/ornaments.gp", &song);
    let to_gp3 = |command: &str, input: &Path, output: &Path, extra: &[&str]| {
        let mut args: Vec<OsString> = vec![
            command.into(),
            input.into(),
            "--to".into(),
            "gp3".into(),
            "-o".into(),
            output.into(),
        ];
        args.extend(extra.iter().map(OsString::from));
        gscore_cli::run_cli(args)
    };
    let refused = to_gp3("convert-all", &folder, &dir.join("no"), &[]).unwrap_err();
    assert!(refused.to_string().contains("failed 1."), "{refused}");

    // The same lines as `convert` has for the one file.
    let losses = ["--allow-losses"];
    let one = to_gp3("convert", &song, &dir.join("one.gp3"), &losses).unwrap();
    let all = to_gp3("convert-all", &folder, &dir.join("all"), &losses).unwrap();
    assert!(one.contains("could not keep"), "{one}");
    for line in one.lines().skip(1) {
        assert!(all.contains(line.trim_end()), "{line}\nis not in\n{all}");
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn an_existing_output_is_skipped_and_left_as_it_was() {
    let dir = temp_dir("existing");
    let folder = dir.join("in");
    let output = dir.join("out");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::create_dir_all(&output).unwrap();
    copy("basic/ornaments.gp5", &folder.join("song.gp5"));
    let existing = output.join("song.gp");
    std::fs::write(&existing, b"keep me").unwrap();
    let before = std::fs::read(folder.join("song.gp5")).unwrap();

    let report = convert_all(&folder, &output, &[]).unwrap();
    assert!(
        report.contains("Skipped ") && report.contains("song.gp5"),
        "{report}"
    );
    assert!(report.contains("already exists"), "{report}");
    assert!(
        report.contains("Converted 0, skipped 1, failed 0."),
        "{report}"
    );
    assert_eq!(std::fs::read(&existing).unwrap(), b"keep me");
    assert_eq!(std::fs::read(folder.join("song.gp5")).unwrap(), before);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn subfolders_are_converted_only_with_recursive_and_keep_their_names() {
    let dir = temp_dir("folders");
    let folder = dir.join("in");
    let sub = folder.join("sub");
    std::fs::create_dir_all(&sub).unwrap();
    copy("basic/note_lengths.gp5", &folder.join("root.gp5"));
    copy("basic/ornaments.gp5", &sub.join("nested.gp5"));
    let root_before = std::fs::read(folder.join("root.gp5")).unwrap();
    let nested_before = std::fs::read(sub.join("nested.gp5")).unwrap();

    let flat = dir.join("flat");
    let report = convert_all(&folder, &flat, &[]).unwrap();
    assert!(
        report.contains("Converted 1, skipped 0, failed 0."),
        "{report}"
    );
    assert!(flat.join("root.gp").is_file());
    assert!(!flat.join("sub").exists());

    let deep = dir.join("deep");
    let report = convert_all(&folder, &deep, &["--recursive"]).unwrap();
    assert!(
        report.contains("Converted 2, skipped 0, failed 0."),
        "{report}"
    );
    assert!(deep.join("root.gp").is_file());
    assert!(deep.join("sub").join("nested.gp").is_file());
    assert_eq!(std::fs::read(folder.join("root.gp5")).unwrap(), root_before);
    assert_eq!(
        std::fs::read(sub.join("nested.gp5")).unwrap(),
        nested_before
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[cfg(unix)]
#[test]
fn a_link_to_a_folder_is_not_followed() {
    let dir = temp_dir("link");
    let folder = dir.join("in");
    let outside = dir.join("outside");
    let output = dir.join("out");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    copy("basic/note_lengths.gp5", &folder.join("root.gp5"));
    copy("basic/ornaments.gp5", &outside.join("linked.gp5"));
    std::os::unix::fs::symlink(&outside, folder.join("link")).unwrap();

    let report = convert_all(&folder, &output, &["--recursive"]).unwrap();
    assert!(
        report.contains("Converted 1, skipped 0, failed 0."),
        "{report}"
    );
    assert!(output.join("root.gp").is_file());
    assert!(!output.join("link").exists());
    std::fs::remove_dir_all(dir).unwrap();
}

#[cfg(unix)]
#[test]
fn an_unreadable_subfolder_is_one_failure_and_the_other_files_convert() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = temp_dir("unreadable");
    let folder = dir.join("in");
    let locked = folder.join("locked");
    let output = dir.join("out");
    std::fs::create_dir_all(&locked).unwrap();
    copy("basic/steel_guitar_dadgad.gp5", &folder.join("good.gp5"));
    copy("basic/note_lengths.gp5", &locked.join("hidden.gp5"));
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
    if std::fs::read_dir(&locked).is_ok() {
        // Running as root: the folder can be read anyway; nothing to test.
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        return;
    }

    let error = convert_all(&folder, &output, &["--recursive"]).unwrap_err();
    let report = error.to_string();
    assert!(
        report.contains("Failed ") && report.contains("locked") && report.contains("cannot read"),
        "{report}"
    );
    assert!(report.contains("good.gp5"), "{report}");
    assert!(
        report.contains("Converted 1, skipped 0, failed 1."),
        "{report}"
    );
    assert!(output.join("good.gp").is_file());
    assert!(!output.join("locked").exists());

    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
}

#[cfg(unix)]
#[test]
fn a_link_to_a_song_is_converted_like_a_file() {
    use std::os::unix::fs::symlink;
    let dir = temp_dir("link-file");
    let folder = dir.join("in");
    let outside = dir.join("outside");
    let output = dir.join("out");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    let song = outside.join("song.gp5");
    copy("basic/note_lengths.gp5", &song);
    symlink(&song, folder.join("linked.gp5")).unwrap();

    let report = convert_all(&folder, &output, &[]).unwrap();
    assert!(
        report.contains("Converted 1, skipped 0, failed 0."),
        "{report}"
    );
    assert!(output.join("linked.gp").is_file());
    std::fs::remove_dir_all(dir).unwrap();
}

#[cfg(unix)]
#[test]
fn a_broken_link_fails_with_its_reason_and_the_other_files_convert() {
    use std::os::unix::fs::symlink;
    let dir = temp_dir("broken-link");
    let folder = dir.join("in");
    let output = dir.join("out");
    std::fs::create_dir_all(&folder).unwrap();
    copy("basic/note_lengths.gp5", &folder.join("good.gp5"));
    symlink(folder.join("missing.gp5"), folder.join("broken.gp5")).unwrap();

    let error = convert_all(&folder, &output, &[]).unwrap_err();
    let report = error.to_string();
    assert!(
        report.contains("Failed ") && report.contains("broken.gp5"),
        "{report}"
    );
    assert!(report.contains("cannot read"), "{report}");
    assert!(report.contains("good.gp5"), "{report}");
    assert!(
        report.contains("Converted 1, skipped 0, failed 1."),
        "{report}"
    );
    assert!(output.join("good.gp").is_file());
    std::fs::remove_dir_all(dir).unwrap();
}
