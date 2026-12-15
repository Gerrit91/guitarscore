//! Golden outputs of the diff text renderer, with pairs built from `testdata/basic/` using
//! edit commands. The model diff and sound diff engines are stubs in A0, so the
//! `SongDiff`/`SoundDiff` values are hand-built here to match the edits; the old/new songs
//! are real edited files, so the ASCII tab and beat wording come from real data.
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
use gscore_model::{
    BarAlignment, BarDiff, BarPair, BeatChange, BeatPos, FieldChange, Fraction, HeaderChange,
    NoteChange, Song, SongDiff, Summary, TrackDiff, VoiceDiff,
};
use gscore_sound_state::{BlockChange, BlockChangeKind, SoundDiff, TrackSoundDiff};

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

fn field(what: &'static str, before: &str, after: &str) -> FieldChange {
    FieldChange {
        what,
        before: before.to_owned(),
        after: after.to_owned(),
    }
}

fn aligned(count: usize) -> BarAlignment {
    BarAlignment(
        (0..count)
            .map(|index| BarPair::Same {
                old: index,
                new: index,
            })
            .collect(),
    )
}

fn matched_track(old: usize, new: usize, mutated: impl FnOnce(&mut TrackDiff)) -> TrackDiff {
    let mut track = TrackDiff::Matched {
        old,
        new,
        renamed: None,
        fields: Vec::new(),
        sound_changes: Vec::new(),
        bars: Vec::new(),
    };
    mutated(&mut track);
    track
}

fn render(old: &Song, new: &Song, song_diff: &SongDiff, sound_diff: &SoundDiff) -> String {
    let options = RenderOptions {
        old_label: "old.gp".to_owned(),
        new_label: "new.gp".to_owned(),
        width: 100,
        paint: Paint::new(ColorChoice::Never.enabled(false)),
    };
    render_diff(old, new, song_diff, sound_diff, &options)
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
