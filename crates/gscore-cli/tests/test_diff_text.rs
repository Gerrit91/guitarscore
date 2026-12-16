//! `gscore-cli diff-text`: stable song text for git's textconv driver.

#![allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing
)]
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
        "gscore-difftext-{name}-{}-{nanos}-{n}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn diff_text(file: &Path) -> String {
    gscore_cli::run_cli([OsString::from("diff-text"), file.as_os_str().to_owned()])
        .unwrap_or_else(|error| panic!("diff-text {}: {error}", file.display()))
}

/// The `bar N | ...` blocks (one per bar and track), split on their blank-line separators.
fn bar_blocks(text: &str) -> Vec<&str> {
    text.split("\n\n")
        .filter(|block| block.starts_with("bar "))
        .collect()
}

#[test]
fn diff_text_is_stable_across_a_gp7_save_and_reopen() {
    let dir = temp_dir("stable");
    for relative in [
        "basic/steel_guitar_dadgad.gp",
        "basic/note_lengths.gp",
        "basic/ornaments.gp",
    ] {
        let input = testdata(relative);
        let saved = dir.join("saved.gp");
        gscore_cli::run_cli([
            OsString::from("convert"),
            input.as_os_str().to_owned(),
            OsString::from("-o"),
            saved.as_os_str().to_owned(),
        ])
        .unwrap_or_else(|error| panic!("convert {relative}: {error}"));
        let before = diff_text(&input);
        let after = diff_text(&saved);
        assert_eq!(before, after, "{relative} changed after a GP7 round trip");
        assert!(before.contains("summaries\n"), "{relative}: {}", before);
        assert!(before.contains("sound\n"), "{relative}: {}", before);
        assert!(before.contains("bar 1 | "), "{relative}: {}", before);
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn one_bar_edit_changes_only_that_bars_block() {
    let dir = temp_dir("onebar");
    let input = testdata("basic/note_lengths.gp");
    let edited = dir.join("edited.gp");
    gscore_cli::run_cli([
        OsString::from("edit"),
        input.as_os_str().to_owned(),
        OsString::from("-o"),
        edited.as_os_str().to_owned(),
        OsString::from("-c"),
        OsString::from("set_fret track=1 measure=3 beat=1 string=1 fret=5"),
    ])
    .unwrap();
    let before = diff_text(&input);
    let after = diff_text(&edited);
    let before_blocks = bar_blocks(&before);
    let after_blocks = bar_blocks(&after);
    assert_eq!(before_blocks.len(), after_blocks.len());
    assert!(before_blocks.len() > 1);
    let changed: Vec<usize> = before_blocks
        .iter()
        .zip(&after_blocks)
        .enumerate()
        .filter(|(_, (before, after))| before != after)
        .map(|(index, _)| index)
        .collect();
    assert_eq!(changed.len(), 1, "{before}\n---\n{after}");
    let changed_block = after_blocks[changed[0]];
    assert!(changed_block.starts_with("bar 3 | "), "{changed_block}");
    assert!(changed_block.contains("fret 5"), "{changed_block}");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn blocks_contain_beats_in_words_then_ascii_tab() {
    let input = testdata("basic/steel_guitar_dadgad.gp");
    let text = diff_text(&input);
    let block = bar_blocks(&text)[0];
    let beat_line = block
        .lines()
        .position(|line| line.contains("beat 1: eighth note: string 6 fret 0"))
        .unwrap_or_else(|| panic!("no beat description in\n{block}"));
    let tab_line = block
        .lines()
        .position(|line| line.starts_with("  D |"))
        .unwrap_or_else(|| panic!("no ASCII tab in\n{block}"));
    assert!(beat_line < tab_line, "{block}");
    assert!(
        block.contains("  D |-----------------0----------||"),
        "{block}"
    );
}
