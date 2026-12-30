//! The merge compares what is stored, the diff what the music means. Where the diff finds
//! nothing, the merge must not ask either: a save can store the same music differently.
//! The other direction, a change the merge must not pass over, is in gscore-cli's workflows.
#![allow(clippy::unwrap_used, clippy::panic, missing_docs)]

use gscore_io::{FileFormat, export_to_bytes, import_guitar_pro_from_bytes};
use gscore_model::diff::{SongDiff, TrackDiff};
use gscore_model::{MergeConflict, Song, diff, merge_two};

fn read(name: &str) -> Song {
    let path = format!("{}/../../testdata/basic/{name}", env!("CARGO_MANIFEST_DIR"));
    let bytes = std::fs::read(path).unwrap();
    import_guitar_pro_from_bytes(&bytes).unwrap().song
}

/// `song` saved as `format` and read again.
fn saved(song: &Song, format: FileFormat) -> Song {
    let bytes = export_to_bytes(song, format).unwrap();
    import_guitar_pro_from_bytes(&bytes).unwrap().song
}

/// Whether the diff has a change where the conflict is: in its bar (of its track), of its
/// track, or of the song.
fn diff_shows(diff: &SongDiff, conflict: &MergeConflict) -> bool {
    let track = diff.tracks.iter().find_map(|entry| match entry {
        TrackDiff::Matched {
            old,
            fields,
            sound_changes,
            bars,
            ..
        } if Some(*old) == conflict.track => Some((fields, sound_changes, bars)),
        _ => None,
    });
    match (conflict.bar, track) {
        (Some(bar), Some((_, sounds, bars))) => {
            bars.iter().any(|changed| changed.old == Some(bar))
                || sounds.iter().any(|change| change.old_bar == Some(bar))
        }
        (Some(bar), None) => diff
            .headers
            .iter()
            .any(|header| header.old == Some(bar) && !header.fields.is_empty()),
        (None, Some((fields, _, _))) => !fields.is_empty(),
        (None, None) => !diff.song.is_empty() || !diff.summaries.is_empty(),
    }
}

#[test]
fn the_merge_asks_only_where_the_diff_shows_a_change() {
    let mut wrong = Vec::new();
    for name in [
        "advanced_ornaments",
        "multi_staff",
        "note_lengths",
        "ornaments",
        "staff",
        "steel_guitar_dadgad",
    ] {
        let song = read(&format!("{name}.gp"));
        let gp7 = saved(&song, FileFormat::Gp);
        for (how, other) in [
            ("saved as GP7", gp7.clone()),
            ("saved twice", saved(&gp7, FileFormat::Gp)),
        ] {
            // Either one may be mine.
            for (side, mine, theirs) in [("theirs", &song, &other), ("mine", &other, &song)] {
                let found = diff(mine, theirs);
                for conflict in &merge_two(mine, theirs, &[]).conflicts {
                    if !diff_shows(&found, conflict) {
                        let detail: String = conflict.detail.chars().take(90).collect();
                        let place = &conflict.location;
                        wrong.push(format!("{name} {how} as {side}: {place}: {detail}"));
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}:\n{}", wrong.len(), wrong.join("\n"));
}
