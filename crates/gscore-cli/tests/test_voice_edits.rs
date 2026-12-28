//! Notes in another voice sound as before: over random songs and ranges, moving notes to
//! another voice and swapping two voices keep every note's time, length, pitch and
//! loudness, make no bar too long, and are undone without a trace.

#![allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]
#![allow(unused_crate_dependencies)]

use std::collections::BTreeMap;

use gscore_edit::TabEditor;
use gscore_model::{Song, TrackIndex, differences};
use gscore_play::Sequence;

mod sessions;

use sessions::{Rng, random_edit, run, songs};

/// Every note `song` plays, in an order that does not depend on the voices.
fn heard(song: &Song) -> Vec<String> {
    let sequence = Sequence::new(song, None).unwrap();
    let mut struck: BTreeMap<_, usize> = BTreeMap::new();
    // When the notes of a strum are heard, and the beat they belong to.
    let mut strummed = BTreeMap::new();
    for note in &sequence.performance.notes {
        let string = (note.track, note.string);
        *struck.entry((string, note.onset)).or_default() += 1;
        if note.stroke.is_some() {
            let _ = strummed.insert((string, note.start), note.onset);
        }
    }
    let notes = sequence.performance.notes.iter();
    let mut notes: Vec<_> = notes
        .map(|note| {
            let mut note = *note;
            // The two parts of a divided chord are strummed each on its own, so within the
            // stroke a note may come a little earlier or later.
            if note.stroke.is_some() {
                (note.start, note.end) = (note.onset, note.onset);
            }
            // So does the end of the note before on that string.
            if let Some(onset) = strummed.get(&((note.track, note.string), note.end)) {
                note.end = *onset;
            }
            // One string struck by two voices at once cannot be played; which of the two notes
            // rings on is up to their order.
            if struck.get(&((note.track, note.string), note.onset)) != Some(&1) {
                note.end = note.start;
            }
            format!("{:06} {:06} {note:?}", note.start, note.end)
        })
        .collect();
    notes.sort();
    notes
}

/// When every note starts, on which string and with which pitch.
fn struck(song: &Song) -> std::collections::BTreeSet<(usize, u64, u8, u8)> {
    let sequence = Sequence::new(song, None).unwrap();
    let notes = sequence.performance.notes.iter();
    let place = |note: &gscore_play::PlayedNote| (note.track, note.onset, note.string, note.key);
    notes.map(place).collect()
}

/// The bars whose notes and rests are longer than their time signature.
fn too_long(song: &Song) -> usize {
    let issues = song.issues();
    let long = |issue: &&gscore_model::Issue| format!("{issue:?}").contains("Overfull");
    let bars = issues.iter().filter(long);
    let bars: std::collections::BTreeSet<_> = bars
        .map(|issue| (issue.track, issue.staff, issue.measure))
        .collect();
    bars.len()
}

fn voice_edit(rng: &mut Rng, song: &Song) -> String {
    let last = i32::try_from(song.measure_count()).unwrap();
    let from = rng.number(1, last);
    let to = (from + rng.number(0, 2)).min(last);
    let track = rng.number(1, i32::try_from(song.track_count()).unwrap());
    // Every other swap takes the whole track, where no hairpin is cut.
    let (from, to) = if rng.number(0, 1) == 0 {
        (1, last)
    } else {
        (from, to)
    };
    let range = format!("track={track} from={from} to={to}");
    let one = rng.number(1, 3);
    let other = 1 + (one + rng.number(0, 1)) % 3;
    if rng.number(0, 2) == 0 {
        return format!("swap_voices {range} from_voice={one} to_voice={other}");
    }
    let strings = rng.one(&[
        "",
        " strings=5,6",
        " strings=1,2",
        " strings=3",
        " strings=4,5,6",
    ]);
    format!("move_to_voice {range}{strings} from_voice={one} to_voice={other}")
}

#[test]
fn another_voice_sounds_the_same_and_is_undone() {
    let seeds = std::env::var("SEEDS").map_or(4, |seeds| seeds.parse().unwrap());
    let mut wrong: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    let (mut moved, mut swapped) = (0, 0);
    for (name, song) in songs() {
        for seed in 0..seeds {
            let mut rng = Rng(seed);
            let mut editor = TabEditor::new(song.clone(), TrackIndex::new(0));
            for step in 0..120 {
                if step % 3 == 0 {
                    let _ = run(&mut editor, &random_edit(&mut rng, &song));
                    continue;
                }
                let line = voice_edit(&mut rng, editor.song());
                let before = editor.song().clone();
                if !run(&mut editor, &line) {
                    assert!(differences(&before, editor.song()).is_empty(), "{line}");
                    continue;
                }
                let swap = line.starts_with("swap");
                *if swap { &mut swapped } else { &mut moved } += 1;
                let mut fault = |what, detail: String| {
                    let place = format!("{name}, seed {seed}, step {step}: {line}\n{detail}");
                    wrong.entry(what).or_default().push(place);
                };
                let (was, now) = (heard(&before), heard(editor.song()));
                // A swap of some bars takes joined notes along, but may cut a hairpin.
                let whole = line.contains(&format!(" from=1 to={} ", before.measure_count()));
                let same = if swap && !whole {
                    struck(editor.song()) == struck(&before)
                } else {
                    was == now
                };
                if !same {
                    let lost = was.iter().filter(|note| !now.contains(note)).take(2);
                    let new = now.iter().filter(|note| !was.contains(note)).take(2);
                    let kind = if swap {
                        "swap is heard"
                    } else {
                        "move is heard"
                    };
                    fault(
                        kind,
                        format!(
                            "-{:#?}\n+{:#?}",
                            lost.collect::<Vec<_>>(),
                            new.collect::<Vec<_>>()
                        ),
                    );
                }
                if too_long(editor.song()) > too_long(&before) {
                    fault("bar too long", String::new());
                }
                let mut undone = editor.song().clone();
                let after = undone.clone();
                let _ = editor.undo().unwrap();
                if !differences(&before, editor.song()).is_empty() {
                    fault("not undone", String::new());
                }
                let _ = editor.redo().unwrap();
                undone.clone_from(editor.song());
                if !differences(&after, &undone).is_empty() {
                    fault("not redone", String::new());
                }
            }
        }
    }
    println!("{moved} moves, {swapped} swaps");
    assert!(
        moved > 100 && swapped > 100,
        "{moved} moves, {swapped} swaps"
    );
    let counts: Vec<_> = wrong.iter().map(|(what, all)| (what, all.len())).collect();
    let first: Vec<_> = wrong.values().flat_map(|all| all.iter().take(3)).collect();
    assert!(
        wrong.is_empty(),
        "{counts:?}\n{}",
        first
            .iter()
            .map(|s| s.as_str())
            .collect::<Vec<_>>()
            .join("\n\n")
    );
}
