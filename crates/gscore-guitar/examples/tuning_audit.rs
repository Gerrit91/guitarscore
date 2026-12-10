//! Measures how in tune every note of every pluck set plays: each set's instrument, on its
//! standard strings and the lower strings of drop tunings, at frets 0-15 and two strengths,
//! struck as playback strikes it (and with the computed strike, for comparison).
//!
//! ```text
//! cargo run --release -p gscore-guitar --example tuning_audit [-- SET ...]
//! ```
//!
//! For each note, in cents (see [`gscore_guitar::tuning`]): the attack against the string
//! it starts, and while it rings the fundamental and the heard pitch against the nominal
//! one. `AUDIT_ALL=1` lists every note; the worst are listed last.
//! `tests/test_tuning.rs` holds every note within limits.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::print_stdout,
    clippy::print_stderr,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::float_arithmetic
)]

// Dev-dependencies are shared by every example and test; `stats_alloc` belongs to the
// no-allocation test, this marks it for the example's unused-dependency check.
use stats_alloc as _;

use gscore_guitar::tuning::{Strike, measure};
use gscore_guitar::{GuitarModel, PluckBank, PluckSet, frequency};

const RATE: f32 = 48_000.0;
const FRETS: [u8; 10] = [0, 1, 3, 5, 7, 8, 10, 12, 14, 15];
const VELOCITIES: [f32; 2] = [0.5, 0.85];

/// The open strings (MIDI keys) a set is played on: standard and the drop tunings' lowest.
fn opens(instrument: GuitarModel) -> &'static [u8] {
    match instrument {
        // A0 B0 (five-string, drop A), D1, then E A D G.
        GuitarModel::Bass => &[21, 23, 26, 28, 33, 38, 43],
        // A1 B1 D2 (drop tunings), then E A D G B E.
        _ => &[33, 35, 38, 40, 45, 50, 55, 59, 64],
    }
}

struct Row {
    label: String,
    attack: f32,
    fundamental: f32,
    heard: f32,
}

fn audit(set: Option<PluckSet>, instrument: GuitarModel) -> Vec<Row> {
    // A palm-mute set's takes play palm-muted, as hard as they were muted.
    let palm = set.and_then(PluckSet::palm_weight);
    let model = gscore_guitar::StringModel {
        palm_mute: palm.unwrap_or(instrument.strings().palm_mute),
        ..instrument.strings()
    };
    let bank = set.map(|set| PluckBank::shared(set, RATE as u32).expect("the pluck set"));
    let name = set.map_or_else(|| format!("{instrument:?}-computed"), |s| format!("{s:?}"));
    let mut rows = Vec::new();
    for &key in opens(instrument) {
        let open = frequency(key, 0.0);
        for fret in FRETS {
            for velocity in VELOCITIES {
                let hz = open * (f32::from(fret) / 12.0).exp2();
                let strike = match bank.as_ref() {
                    Some(bank) => match bank.choose(open, fret, velocity) {
                        Some((pluck, amplitude, speed)) if palm.is_some() => {
                            Strike::RecordedPalm(pluck, amplitude, speed)
                        }
                        Some((pluck, amplitude, speed)) => {
                            Strike::Recorded(pluck, amplitude, speed)
                        }
                        None => continue,
                    },
                    None => Strike::Computed(velocity),
                };
                let Some(tuning) = measure(model, open, hz, strike, RATE) else {
                    continue;
                };
                rows.push(Row {
                    label: format!("{name:<18} key {key:>2} fret {fret:>2} vel {velocity:.2}"),
                    attack: tuning.attack,
                    fundamental: tuning.fundamental,
                    heard: tuning.heard,
                });
            }
        }
    }
    rows
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut jobs: Vec<(Option<PluckSet>, GuitarModel)> = PluckSet::ALL
        .into_iter()
        .map(|set| (Some(set), set.instrument()))
        .collect();
    for instrument in [GuitarModel::Electric, GuitarModel::Bass, GuitarModel::Steel] {
        jobs.push((None, instrument));
    }
    jobs.retain(|(set, instrument)| {
        let name = set.map_or_else(|| format!("{instrument:?}"), |s| format!("{s:?}"));
        args.is_empty() || args.iter().any(|w| name.eq_ignore_ascii_case(w))
    });
    let results: Vec<(String, Vec<Row>)> = std::thread::scope(|scope| {
        let handles: Vec<_> = jobs
            .iter()
            .map(|&(set, instrument)| {
                scope.spawn(move || {
                    let name = set
                        .map_or_else(|| format!("{instrument:?}-computed"), |s| format!("{s:?}"));
                    (name, audit(set, instrument))
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    println!(
        "{:<18} {:>8} {:>9} {:>8} {:>8} {:>9} {:>6}",
        "set", "attack", "|att|max", "fund", "heard", "|hrd|max", "notes"
    );
    let mut all: Vec<&Row> = Vec::new();
    for (name, rows) in &results {
        let mean = |f: fn(&Row) -> f32| rows.iter().map(f).sum::<f32>() / rows.len() as f32;
        let most = |f: fn(&Row) -> f32| rows.iter().map(|r| f(r).abs()).fold(0.0, f32::max);
        println!(
            "{:<18} {:>+8.1} {:>9.1} {:>+8.1} {:>+8.1} {:>9.1} {:>6}",
            name,
            mean(|r| r.attack),
            most(|r| r.attack),
            mean(|r| r.fundamental),
            mean(|r| r.heard),
            most(|r| r.heard),
            rows.len()
        );
        all.extend(rows);
    }
    let line = |row: &Row| {
        println!(
            "{}  attack {:>+6.1}  fund {:>+6.1}  heard {:>+6.1}",
            row.label, row.attack, row.fundamental, row.heard
        );
    };
    if std::env::var_os("AUDIT_ALL").is_some() {
        all.iter().for_each(|row| line(row));
    }
    all.sort_by(|a, b| {
        let worst = |r: &Row| r.attack.abs().max(r.heard.abs());
        worst(a).total_cmp(&worst(b))
    });
    println!("\nworst notes:");
    all.iter().rev().take(20).rev().for_each(|row| line(row));
}
