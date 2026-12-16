//! Unit tests for `diff` argument parsing.

use super::*;

fn args(list: &[&str]) -> Vec<OsString> {
    list.iter().map(OsString::from).collect()
}

#[test]
fn plain_two_file_form_keeps_names_and_auto_color() {
    let request = parse(&args(&["old.gp", "new.gp"]), false).unwrap();
    assert_eq!(
        request,
        Request::Compare {
            old: Side::File(PathBuf::from("old.gp")),
            new: Side::File(PathBuf::from("new.gp")),
            old_label: "old.gp".to_owned(),
            new_label: "new.gp".to_owned(),
            width: DEFAULT_WIDTH,
            color: ColorChoice::Auto,
            git_form: false,
            tab_only: false,
        }
    );
}

#[test]
fn tab_only_flag_is_recognized_in_both_forms() {
    let request = parse(&args(&["--tab-only", "old.gp", "new.gp"]), false).unwrap();
    assert!(matches!(request, Request::Compare { tab_only: true, .. }));
    let zero = "0000000000000000000000000000000000000000";
    let hex = "ce013625030ba8dba906f756967f9e9ca394464a";
    let git = parse(
        &args(&[
            "--tab-only",
            "a.gp",
            "/dev/null",
            zero,
            "100644",
            "a.gp",
            hex,
            "100644",
        ]),
        false,
    )
    .unwrap();
    assert!(matches!(
        git,
        Request::Compare {
            tab_only: true,
            git_form: true,
            ..
        }
    ));
}

#[test]
fn svn_form_keeps_labels_and_ignores_flags() {
    let request = parse(
        &args(&[
            "-u",
            "-L",
            "old label",
            "-L",
            "new label",
            "-x",
            "-w",
            "--extensions",
            "ignored",
            "--width",
            "60",
            "--color=always",
            "a",
            "b",
        ]),
        true,
    )
    .unwrap();
    match request {
        Request::Compare {
            old_label,
            new_label,
            width,
            color,
            git_form,
            ..
        } => {
            assert_eq!(old_label, "old label");
            assert_eq!(new_label, "new label");
            assert_eq!(width, 60);
            assert_eq!(color, ColorChoice::Always);
            assert!(!git_form);
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn svn_form_without_color_defaults_to_never() {
    let request = parse(&args(&["-u", "-L", "a", "-L", "b", "a", "b"]), true).unwrap();
    match request {
        Request::Compare {
            color, git_form, ..
        } => {
            assert_eq!(color, ColorChoice::Never);
            assert!(!git_form);
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn git_seven_argument_form_is_detected_by_shape() {
    let zero = "0000000000000000000000000000000000000000";
    let hex = "ce013625030ba8dba906f756967f9e9ca394464a";
    let request = parse(
        &args(&[
            "songs/a.gp",
            "/dev/null",
            ".",
            ".",
            "songs/a.gp",
            hex,
            "100644",
        ]),
        false,
    )
    .unwrap();
    match request {
        Request::Compare {
            old,
            new,
            old_label,
            new_label,
            color,
            git_form,
            ..
        } => {
            assert_eq!(old, Side::Missing);
            assert_eq!(new, Side::File(PathBuf::from("songs/a.gp")));
            assert_eq!(old_label, "songs/a.gp (old)");
            assert_eq!(new_label, "songs/a.gp (new)");
            assert_eq!(color, ColorChoice::Never);
            assert!(git_form);
        }
        other => panic!("{other:?}"),
    }
    let modified = parse(
        &args(&["a.gp", "/tmp/old", hex, "100644", "a.gp", zero, "100644"]),
        false,
    )
    .unwrap();
    assert!(matches!(
        modified,
        Request::Compare {
            old: Side::File(_),
            new: Side::File(_),
            git_form: true,
            ..
        }
    ));
}

#[test]
fn git_empty_blob_without_a_helper_file_is_a_missing_side() {
    let request = parse(
        &args(&[
            "empty.gp",
            "/dev/null",
            "e69de29bb2d1d6434b8b29ae775ad8c2e48c5391",
            "100644",
            "empty.gp",
            "e69de29bb2d1d6434b8b29ae775ad8c2e48c5391",
            "100644",
        ]),
        false,
    )
    .unwrap();
    assert!(matches!(
        request,
        Request::Compare {
            old: Side::Missing,
            new: Side::Missing,
            git_form: true,
            ..
        }
    ));
}

#[test]
fn one_argument_is_gits_unmerged_path_form() {
    let request = parse(&args(&["conflicted.gp"]), false).unwrap();
    assert_eq!(
        request,
        Request::Unmerged {
            path: PathBuf::from("conflicted.gp"),
            color: ColorChoice::Never,
        }
    );
}

#[test]
fn wrong_count_is_an_error() {
    assert!(parse(&[], false).is_err());
    assert!(parse(&args(&["a", "b", "c"]), false).is_err());
}

#[test]
fn bare_gnu_flags_are_recognized_but_help_is_not() {
    assert!(looks_like_gnu_diff(&args(&["-u", "a", "b"])));
    assert!(looks_like_gnu_diff(&args(&["-L", "x", "a", "b"])));
    // Subversion's `-x` extensions are passed straight to the diff command.
    assert!(looks_like_gnu_diff(&args(&[
        "--tab-only",
        "-L",
        "a",
        "b",
        "x",
        "y"
    ])));
    assert!(looks_like_gnu_diff(&args(&["--width=80", "-u", "x", "y"])));
    assert!(looks_like_gnu_diff(&args(&["--unified=3", "a", "b"])));
    assert!(!looks_like_gnu_diff(&args(&["--help"])));
    assert!(!looks_like_gnu_diff(&args(&["diff", "a", "b"])));
    assert!(!looks_like_gnu_diff(&args(&["--bogus"])));
}
