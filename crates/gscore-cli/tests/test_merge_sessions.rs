//! Two people edit copies of one song (`gscore-edit`), save them (`gscore-session`,
//! `gscore-io`), and the copies are compared and merged (`gscore-model`,
//! `gscore-sound-state`): nothing one of them changed may get lost, nothing may be asked
//! that has one answer, and what comes out can be saved and plays (`gscore-play`).

#![allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]
#![allow(unused_crate_dependencies)]

use std::path::Path;

use gscore_edit::TabEditor;
use gscore_model::{Choice, Difference, Song, TrackIndex, differences};
use gscore_play::Sequence;
use gscore_session::{FileFormat, SaveOptions};
use gscore_sound_state::merge::{MergeChoices, MergedSong, merge_all, merge_all_two};
use gscore_sound_state::state::{for_editing, for_saving, with_state_applied};
use gscore_sound_state::{SoundDiff, sound_diff};

mod sessions;

use sessions::{run, session, shortened, songs};

/// `song` as a file has it: saved and opened again, or why it cannot be.
fn reopened(song: &Song) -> Result<Song, String> {
    let options = SaveOptions {
        format: FileFormat::Gp,
        allow_losses: false,
    };
    let (saved, _) = for_saving(song.clone());
    let (bytes, _) = gscore_session::save_bytes(&saved, options).map_err(|error| {
        format!("not saved: {error:?}")
            .chars()
            .take(300)
            .collect::<String>()
    })?;
    let opened = gscore_session::open_bytes(Path::new("a.gp"), bytes).unwrap();
    Ok(with_state_applied(opened.0.song))
}

/// `song` after `lines`, as its file has it.
fn edited(song: &Song, lines: &[String]) -> Result<Song, String> {
    let mut editor = TabEditor::new(song.clone(), TrackIndex::new(0));
    for line in lines {
        run(&mut editor, line);
    }
    reopened(editor.song())
}

/// How `got` differs from `wanted` when opened, in its music, its sync or how it plays.
fn unlike(wanted: &Song, got: &Song) -> Option<String> {
    let [wanted, got] = &[wanted, got].map(|song| for_editing(song.clone()));
    let found = differences(wanted, got);
    if !found.is_empty() {
        let found: Vec<String> = found.iter().take(3).map(Difference::readable).collect();
        return Some(found.join("; "));
    }
    let shown = gscore_model::diff(wanted, got);
    if !shown.is_empty() {
        let shown: String = format!("{shown:?}").chars().take(600).collect();
        return Some(format!("the comparison shows {shown}"));
    }
    if wanted.media_state() != got.media_state() {
        return Some("the linked recording".to_owned());
    }
    let played = |song: &Song| Sequence::new(song, None).ok();
    (played(wanted) != played(got)).then(|| "how it plays".to_owned())
}

const MINE: MergeChoices<'static> = MergeChoices {
    score: &[],
    sound: &[],
};
const THEIRS: MergeChoices<'static> = MergeChoices {
    score: &[Choice::Theirs; 4096],
    sound: &[Choice::Theirs; 4096],
};

fn questions(merged: &MergedSong) -> usize {
    merged.score.conflicts.len() + merged.sound.conflicts.len()
}

/// What goes wrong when only one side changed `base` into `changed`.
fn one_side(base: &Song, changed: &Song) -> Option<String> {
    let shown = gscore_model::diff(base, changed);
    let sound = sound_diff(base, changed, &shown.track_pairings());
    if shown.is_empty()
        && sound == SoundDiff::default()
        && let Some(hidden) = unlike(base, changed)
    {
        return Some(format!("the comparison does not show {hidden}"));
    }
    for (what, mine, theirs) in [
        ("mine", changed, base),
        ("theirs", base, changed),
        ("both", changed, changed),
    ] {
        let merged = merge_all(base, mine, theirs, MINE);
        if questions(&merged) > 0 {
            let asked: Vec<&str> = (merged.score.conflicts.iter())
                .map(|conflict| conflict.location.as_str())
                .collect();
            return Some(format!("{what} changed, asked: {asked:?}"));
        }
        if let Some(what_else) = unlike(changed, &merged.song) {
            return Some(format!("{what} changed, lost: {what_else}"));
        }
    }
    None
}

/// What goes wrong when the sides changed `base` into `mine` and `theirs`.
fn two_sides(base: &Song, mine: &Song, theirs: &Song) -> Option<String> {
    for (what, choices) in [("mine", MINE), ("theirs", THEIRS)] {
        let merged = merge_all(base, mine, theirs, choices);
        let again = match reopened(&merged.song) {
            Ok(again) => again,
            Err(error) => return Some(format!("merged, {what} chosen, {error}")),
        };
        if let Some(found) = unlike(&merged.song, &again) {
            return Some(format!("merged, {what} chosen, saved differently: {found}"));
        }
    }
    let here = merge_all(base, mine, theirs, MINE);
    let there = merge_all(base, theirs, mine, MINE);
    if (questions(&here) == 0) != (questions(&there) == 0) {
        return Some("asks only one of the two".to_owned());
    }
    for (what, choices, wanted) in [("mine", MINE, mine), ("theirs", THEIRS, theirs)] {
        let merged = merge_all_two(mine, theirs, choices);
        if let Some(found) = unlike(wanted, &merged.song) {
            return Some(format!("without the original, all {what}: {found}"));
        }
    }
    None
}

fn seeds() -> u64 {
    std::env::var("SEEDS").map_or(3, |seeds| seeds.parse().unwrap())
}

/// How many edits a side makes: a few often, as one edit can hide what another one lost.
fn length(seed: u64) -> usize {
    [1, 12, 2][usize::try_from(seed % 3).unwrap()]
}

/// Runs `check` on every test song and seed at the same time, and names what it finds.
fn on_every_song(check: impl Fn(&Song, u64) -> Option<String> + Sync) {
    let songs = songs();
    let faults: Vec<String> = std::thread::scope(|scope| {
        let check = &check;
        let threads: Vec<_> = songs
            .iter()
            .map(|(name, song)| {
                scope.spawn(move || {
                    let base = reopened(song).unwrap();
                    (0..seeds())
                        .filter_map(|seed| {
                            check(&base, seed).map(|fault| format!("{name}, seed {seed}: {fault}"))
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        threads
            .into_iter()
            .flat_map(|thread| thread.join().unwrap())
            .collect()
    });
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}

/// Edits by one person that a comparison or merge once got wrong, on `multi_staff.gp`.
const FOUND: &[&[&str]] = &[
    &["move_track from=3 to=5"],
    &["move_track from=1 to=6"],
    // Two tracks of one name.
    &["move_track from=3 to=4"],
    &["move_track from=4 to=6"],
    &["rename_track track=4 name=Lead", "duplicate_track track=2"],
];

#[test]
fn tracks_one_side_moved_or_copied_stay_where_they_are() {
    let songs = songs();
    let (_, song) = songs
        .iter()
        .find(|(name, _)| name == "multi_staff.gp")
        .unwrap();
    let base = reopened(song).unwrap();
    for lines in FOUND {
        let lines: Vec<String> = lines.iter().map(|&line| line.to_owned()).collect();
        let changed = edited(&base, &lines).unwrap();
        assert_eq!(one_side(&base, &changed), None, "{lines:?}");
        assert_eq!(two_sides(&base, &changed, &base), None, "{lines:?}");
        assert_eq!(two_sides(&base, &base, &changed), None, "{lines:?}");
    }
}

#[test]
fn what_one_side_changed_is_all_there_after_a_merge() {
    on_every_song(|base, seed| {
        let fault = |lines: &[String]| match edited(base, lines) {
            Ok(changed) => one_side(base, &changed),
            Err(error) => Some(error),
        };
        let lines = session(base, seed + 1000, length(seed));
        fault(&lines)?;
        let lines = shortened(lines, |lines| fault(lines).is_some());
        Some(format!("{}\n  {}", fault(&lines)?, lines.join("\n  ")))
    });
}

#[test]
fn what_two_sides_changed_merges_into_a_song_that_can_be_saved() {
    on_every_song(|base, seed| {
        let fault = |mine: &[String], theirs: &[String]| {
            two_sides(base, &edited(base, mine).ok()?, &edited(base, theirs).ok()?)
        };
        let mine = session(base, seed + 2000, length(seed));
        let theirs = session(base, seed + 3000, length(seed));
        fault(&mine, &theirs)?;
        let mine = shortened(mine, |mine| fault(mine, &theirs).is_some());
        let theirs = shortened(theirs, |theirs| fault(&mine, theirs).is_some());
        Some(format!(
            "{}\n mine\n  {}\n theirs\n  {}",
            fault(&mine, &theirs)?,
            mine.join("\n  "),
            theirs.join("\n  ")
        ))
    });
}
