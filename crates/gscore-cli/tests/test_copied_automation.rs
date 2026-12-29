//! Bars copied out of random volume and pan curves, over random meters and pickup bars
//! (`gscore-edit`), must play (`gscore-play`) as they did where they came from, and the
//! bars around them as before; undone, the song plays as it was.
#![allow(
    unused_crate_dependencies,
    clippy::panic,
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]

use gscore_edit::{Command, PasteOptions, Selection, TabEditor};
use gscore_model::{
    MeasureIndex, MixTarget, TrackIndex,
    testing::{GUITAR_6, song},
};
use gscore_play::Sequence;

mod sessions;

use sessions::{Rng, run};

const TRACK: TrackIndex = TrackIndex::new(0);
const BARS: usize = 7;

/// The volume and pan along the written bar `index`.
fn mix(sequence: &Sequence, index: usize) -> Vec<(u8, u8)> {
    let bar = &sequence.measures[index];
    (bar.start..bar.end)
        .step_by(60)
        .map(|tick| {
            let sound = sequence.sound_at(TRACK, tick).unwrap();
            (sound.volume, sound.pan)
        })
        .collect()
}

/// Whether two curves are the same but for the rounding of the values a ramp is cut at.
fn same(a: &[(u8, u8)], b: &[(u8, u8)]) -> bool {
    let near = |a: u8, b: u8| a.abs_diff(b) <= 2;
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|(a, b)| near(a.0, b.0) && near(a.1, b.1))
}

/// What is wrong with the session `seed` names, if anything.
fn fault(seed: u64) -> Option<String> {
    let mut rng = Rng(seed);
    let mut number = |from: usize, to: usize| {
        let ends = (i32::try_from(from).unwrap(), i32::try_from(to).unwrap());
        usize::try_from(rng.number(ends.0, ends.1)).unwrap()
    };
    let mut editor = TabEditor::new(song(&[GUITAR_6], BARS).unwrap(), TRACK);
    let mut told = Vec::new();
    for bar in 1..=BARS {
        let meter = ["4/4", "2/4", "3/4", "6/8"][number(0, 3)];
        let (above, below) = meter.split_once('/').unwrap();
        let line =
            format!("set_time_signature_here measure={bar} numerator={above} denominator={below}");
        run(&mut editor, &line);
        told.push(line);
    }
    let pickup = number(0, 1) == 1;
    if pickup {
        for line in [
            "insert_beat track=1 measure=1 beat=1 duration=1/4",
            "set_fret track=1 measure=1 beat=1 string=1 fret=5",
            "set_pickup pickup=true",
        ] {
            assert!(run(&mut editor, line), "{line}");
            told.push(line.to_owned());
        }
        // The rests go: a pickup bar is as long as what is in it.
        while run(&mut editor, "delete_beat track=1 measure=1 beat=2") {}
        let bar = Sequence::new(editor.song(), None).unwrap().measures[0].clone();
        assert_eq!(bar.end - bar.start, 960, "the pickup bar is a quarter long");
    }
    let master = number(0, 1) == 1;
    for _ in 0..number(1, 6) {
        let measure = MeasureIndex::new(number(0, BARS - 1));
        let position = [0, 250, 333, 500, 1000][number(0, 4)];
        let target = [MixTarget::Volume, MixTarget::Pan][number(0, 1)];
        let value = u8::try_from(number(0, 127)).unwrap();
        let gradual = number(0, 2) > 0;
        let command = if master && number(0, 1) == 1 {
            Command::SetMasterPoint {
                measure,
                position,
                target,
                value,
                gradual,
            }
        } else {
            Command::SetMixPoint {
                track: TRACK,
                measure,
                position,
                target,
                value,
                gradual,
            }
        };
        told.push(format!("{command:?}"));
        editor.execute_command(command).unwrap();
    }
    // The pickup bar is short only at the song's start, so it is not copied.
    let least = usize::from(pickup);
    let first = number(least, BARS - 1);
    let last = number(first, BARS - 1);
    // Nor are bars put before the first one: a song starts with the mixer's values, so a
    // ramp there cannot begin with another.
    let to = number(1, BARS);
    let times = number(1, 2);
    told.push(format!("copy {first}..={last} to {to}, {times} times"));
    let before = Sequence::new(editor.song(), None).unwrap();
    editor.set_selection(Some(Selection::Measures {
        anchor: MeasureIndex::new(first),
        focus: MeasureIndex::new(last),
        track: None,
    }));
    editor.copy_selection().unwrap();
    let options = PasteOptions {
        copies: times,
        ..PasteOptions::default()
    };
    editor
        .paste_measures_inserting_with(MeasureIndex::new(to), options)
        .unwrap();
    let after = Sequence::new(editor.song(), None).unwrap();
    let count = last - first + 1;
    let pasted = (0..count * times).map(|at| (first + at % count, to + at, "pasted"));
    let kept = (0..BARS).map(|bar| {
        let moved = if bar >= to { count * times } else { 0 };
        (bar, bar + moved, "kept")
    });
    for (from, there, what) in pasted.chain(kept) {
        let (was, is) = (mix(&before, from), mix(&after, there));
        if !same(&was, &is) {
            return Some(format!(
                "seed {seed}: bar {from} {what} at {there} plays {is:?}, not {was:?}\n{}",
                told.join("\n")
            ));
        }
    }
    editor.undo().unwrap();
    (Sequence::new(editor.song(), None).unwrap() != before)
        .then(|| format!("seed {seed}: undone differently\n{}", told.join("\n")))
}

#[test]
fn copied_bars_keep_their_volume_and_pan_over_any_meters() {
    let faults: Vec<String> = (0..400).filter_map(fault).collect();
    assert!(
        faults.is_empty(),
        "{} of 400 sessions fail; the first:\n{}",
        faults.len(),
        faults[0]
    );
}
