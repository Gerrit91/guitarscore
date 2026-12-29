//! An edit that says it is not heard (`gscore-edit`) leaves playback running untouched, so
//! what plays (`gscore-play`) must be the same after it.

#![allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]
#![allow(unused_crate_dependencies)]

use std::collections::BTreeMap;
use std::sync::Arc;

use gscore_edit::TabEditor;
use gscore_model::{Song, TrackIndex};
use gscore_play::Sequence;

mod sessions;

use sessions::{Rng, random_edit, run, songs};

/// What `song` plays, without the tracks' names.
fn heard(song: &Song) -> Sequence {
    let mut sequence = Sequence::new(song, None).unwrap();
    for track in &mut sequence.tracks {
        track.name.clear();
    }
    let performance = Arc::make_mut(&mut sequence.performance);
    for track in performance.tracks.iter_mut().chain(&mut performance.silent) {
        track.name.clear();
    }
    sequence
}

#[test]
fn an_edit_that_says_it_is_not_heard_plays_the_same() {
    let seeds = std::env::var("SEEDS").map_or(3, |seeds| seeds.parse().unwrap());
    let mut wrong = BTreeMap::new();
    let mut silent = 0;
    for (name, song) in songs() {
        for seed in 0..seeds {
            let mut rng = Rng(seed);
            let mut editor = TabEditor::new(song.clone(), TrackIndex::new(0));
            for _ in 0..150 {
                let line = random_edit(&mut rng, editor.song());
                let command = gscore_edit::parse_line(&line).unwrap().unwrap();
                let before = command.changes_display_only().then(|| heard(editor.song()));
                if !run(&mut editor, &line) {
                    continue;
                }
                if let Some(before) = before {
                    silent += 1;
                    if heard(editor.song()) != before {
                        let place = format!("{name}, seed {seed}: {line}");
                        let _ = wrong.entry(command.id()).or_insert(place);
                    }
                }
            }
        }
    }
    assert!(silent > 0);
    assert!(wrong.is_empty(), "heard after all: {wrong:#?}");
}
