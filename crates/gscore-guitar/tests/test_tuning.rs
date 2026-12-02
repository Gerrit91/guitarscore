//! Every note of every pluck set, and of the computed strike, plays in tune: on standard
//! strings and the lower strings of drop tunings, at frets 0-15, soft and hard, struck as
//! playback strikes it (2026-12-02, owner: "if people hear that everything is somehow out
//! of tune, we're screwed"). `examples/tuning_audit.rs` shows every note's numbers.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::print_stderr,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::float_arithmetic
)]

use stats_alloc as _;

use gscore_guitar::tuning::{NoteTuning, Strike, measure};
use gscore_guitar::{GuitarModel, PluckBank, PluckSet, frequency};

const RATE: f32 = 48_000.0;
const FRETS: [u8; 7] = [0, 3, 5, 8, 10, 12, 15];
const VELOCITIES: [f32; 2] = [0.5, 0.85];

/// How far a ringing note's heard pitch may lie from its note, cents (all lie within 4 since
/// the stretch tuning; the electric's drop A rang 28 sharp at fret 15 before the stiffness
/// cap followed the instrument).
const HEARD: f32 = 5.0;
/// How far a ringing fundamental may lie (the stretch tuning puts a stiff note's up to
/// about 4 cents flat, so its strong partials lie on the note).
const FUNDAMENTAL: f32 = 6.0;
/// How far an attack may lie from the string it starts, cents. A hard pluck on a low string
/// starts sharp and settles as its swing dies down, the recordings too (a bass take at its
/// own fret, not sped up, 10 cents in its first 160 ms); the computed strike within 3. A
/// drop A's 10th fret, taking a take 9 semitones away, started 34 cents sharp.
const ATTACK: f32 = 20.0;
/// Notes heard and found in tune that ring a little past [`HEARD`], and how far they may.
/// The electric's drop A at fret 8 played hard (farewell bar 14's F, the root of an 8-8
/// power chord) plays its own open-E take, strong in partials 2-5, which on a string this
/// stiff lie sharp: +6.8 cents. The owner heard the bar in tune (2026-12-02). A faster
/// fretted top brought it under 5 but drained a held lead note's fizz under gain, so the
/// note stays as it is.
const HEARD_EXCEPTIONS: [(&str, f32); 1] = [("ElectricPick key 33 fret 8 velocity 0.85", 7.0)];
const COMPUTED_ATTACK: f32 = 4.0;

fn opens(instrument: GuitarModel) -> &'static [u8] {
    match instrument {
        GuitarModel::Bass => &[21, 23, 28, 33, 38, 43],
        _ => &[33, 35, 40, 45, 50, 55, 59, 64],
    }
}

/// Every note of `set` (or the computed strike on `instrument`), labelled.
fn notes(set: Option<PluckSet>, instrument: GuitarModel) -> Vec<(String, NoteTuning)> {
    let model = instrument.strings();
    let bank = set.map(|set| PluckBank::shared(set, RATE as u32).unwrap());
    let mut out = Vec::new();
    for &key in opens(instrument) {
        let open = frequency(key, 0.0);
        for fret in FRETS {
            for velocity in VELOCITIES {
                let hz = open * (f32::from(fret) / 12.0).exp2();
                let strike = match &bank {
                    Some(bank) => {
                        let (pluck, amplitude, speed) = bank.choose(open, fret, velocity).unwrap();
                        Strike::Recorded(pluck, amplitude, speed)
                    }
                    None => Strike::Computed(velocity),
                };
                let tuning = measure(model, open, hz, strike, RATE).unwrap();
                let name =
                    set.map_or_else(|| format!("{instrument:?} computed"), |s| format!("{s:?}"));
                out.push((
                    format!("{name} key {key} fret {fret} velocity {velocity}"),
                    tuning,
                ));
            }
        }
    }
    out
}

#[test]
fn every_note_of_every_set_plays_in_tune() {
    let mut jobs: Vec<(Option<PluckSet>, GuitarModel)> = PluckSet::ALL
        .into_iter()
        .map(|set| (Some(set), set.instrument()))
        .collect();
    jobs.extend(
        [
            GuitarModel::Electric,
            GuitarModel::Steel,
            GuitarModel::Nylon,
            GuitarModel::Bass,
        ]
        .map(|instrument| (None, instrument)),
    );
    let results: Vec<(bool, Vec<(String, NoteTuning)>)> = std::thread::scope(|scope| {
        let handles: Vec<_> = jobs
            .iter()
            .map(|&(set, instrument)| scope.spawn(move || (set.is_some(), notes(set, instrument))))
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let mut failures = Vec::new();
    for (recorded, notes) in &results {
        let attack = if *recorded { ATTACK } else { COMPUTED_ATTACK };
        for (label, tuning) in notes {
            let heard = HEARD_EXCEPTIONS
                .iter()
                .find(|(note, _)| label == note)
                .map_or(HEARD, |(_, limit)| *limit);
            if tuning.heard.abs() > heard
                || tuning.fundamental.abs() > FUNDAMENTAL
                || tuning.attack.abs() > attack
            {
                failures.push(format!(
                    "{label}: attack {:+.1}, fundamental {:+.1}, heard {:+.1} cents",
                    tuning.attack, tuning.fundamental, tuning.heard
                ));
            }
        }
    }
    assert!(failures.is_empty(), "out of tune:\n{}", failures.join("\n"));
}
