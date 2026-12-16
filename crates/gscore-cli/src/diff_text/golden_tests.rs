//! Golden outputs of the diff text renderer, with pairs built from `testdata/basic/` using
//! edit commands and compared through the real model and sound diff engines.
//!
//! `GSCORE_UPDATE_GOLDEN=1` rewrites the files in `tests/golden/diff_*.txt`.

#![allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing
)]

use std::path::PathBuf;

use gscore_edit::{Editor, parse_line};
use gscore_model::{Song, SongDiff};
use gscore_sound_state::SoundDiff;

use super::{ColorChoice, Paint, RenderOptions, render_diff};

fn testdata() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata")
}

fn load(relative: &str) -> Song {
    let path = testdata().join(relative);
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    gscore_io::import_guitar_pro_from_bytes(&bytes)
        .unwrap_or_else(|e| panic!("{relative}: {e}"))
        .song
}

fn edited(relative: &str, commands: &[&str]) -> Song {
    let mut editor = Editor::new(load(relative));
    for command in commands {
        let parsed = parse_line(command)
            .unwrap_or_else(|e| panic!("{command}: {e}"))
            .unwrap_or_else(|| panic!("{command}: empty"));
        editor
            .execute(parsed)
            .unwrap_or_else(|e| panic!("{command}: {e}"));
    }
    editor.into_song()
}

fn diff_of(old: &Song, new: &Song) -> (SongDiff, SoundDiff) {
    let song_diff = gscore_model::diff(old, new);
    let pairings = song_diff.track_pairings();
    let sound_diff = gscore_sound_state::sound_diff(old, new, &pairings);
    (song_diff, sound_diff)
}

fn render(old: &Song, new: &Song, song_diff: &SongDiff, sound_diff: &SoundDiff) -> String {
    let options = RenderOptions {
        old_label: "old.gp".to_owned(),
        new_label: "new.gp".to_owned(),
        width: 100,
        paint: Paint::new(ColorChoice::Never.enabled(false)),
        tab_only: false,
    };
    render_diff(old, new, song_diff, sound_diff, &options)
}

fn render_pair(old: &Song, new: &Song) -> String {
    let (song_diff, sound_diff) = diff_of(old, new);
    render(old, new, &song_diff, &sound_diff)
}

fn check_golden(name: &str, output: &str) {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/golden")
        .join(format!("{name}.txt"));
    if std::env::var_os("GSCORE_UPDATE_GOLDEN").is_some() {
        std::fs::write(&path, output).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        return;
    }
    let expected = std::fs::read_to_string(&path).unwrap_or_else(|e| {
        panic!(
            "cannot read {}: {e} (create it with GSCORE_UPDATE_GOLDEN=1)",
            path.display()
        )
    });
    assert!(
        output == expected,
        "{name} differs from {}\n--- expected ---\n{expected}\n--- actual ---\n{output}",
        path.display()
    );
}

#[cfg(test)]
mod cases;
