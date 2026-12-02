//! Measures how in tune every note of every pluck set plays: each set's instrument, on its
//! standard strings and the lower strings of drop tunings, at frets 0-15 and two strengths,
//! struck as playback strikes it (and with the computed strike, for comparison).
//!
//! ```text
//! cargo run --release -p gscore-guitar --example tuning_audit [-- SET ...]
//! ```
//!
//! For each note, in cents: the attack against the string it starts (partials 1-6 each
//! against the same partial ringing, averaged by the attack's power: the pluck's own pitch),
//! and while it rings the fundamental and the heard pitch against the nominal one (partials
//! 1-6 each against `n` times the nominal pitch, by their power: a stretched string's heard
//! pitch lies above its fundamental). The attack is the first 120 ms after the onset (at 170 BPM an eighth note
//! is 176 ms, so most of a chug), the ring 0.3-0.55 s. The worst notes are listed last.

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

use gscore_guitar::{
    Attack, GuitarModel, PRE_SECONDS, Pluck, PluckBank, PluckColour, PluckSet, StringVoice,
    frequency,
};

const RATE: f32 = 48_000.0;
const BLOCK: usize = 64;
const FRETS: [u8; 10] = [0, 1, 3, 5, 7, 8, 10, 12, 14, 15];
const VELOCITIES: [f32; 2] = [0.5, 0.85];
const PARTIALS: usize = 6;
const ATTACK: (f32, f32) = (0.0, 0.12);
const RING: (f32, f32) = (0.3, 0.55);

/// The open strings (MIDI keys) a set is played on: standard and the drop tunings' lowest.
fn opens(instrument: GuitarModel) -> &'static [u8] {
    match instrument {
        // B0 A0 (five-string, drop A), then E A D G.
        GuitarModel::Bass => &[21, 23, 26, 28, 33, 38, 43],
        // A1 B1 D2 (drop tunings), then E A D G B E.
        _ => &[33, 35, 38, 40, 45, 50, 55, 59, 64],
    }
}

/// The power of `x` at `f` Hz (Hann-windowed).
fn power(x: &[f32], window: &[f32], f: f32) -> f32 {
    let w = std::f32::consts::TAU * f / RATE;
    let (rot_re, rot_im) = (w.cos(), w.sin());
    let (mut c, mut s) = (1.0_f32, 0.0_f32);
    let (mut re, mut im) = (0.0, 0.0);
    for (i, (&v, &h)) in x.iter().zip(window).enumerate() {
        let y = v * h;
        re += y * c;
        im += y * s;
        // Renormalized now and then: the rotation drifts in f32.
        let (nc, ns) = (c * rot_re - s * rot_im, c * rot_im + s * rot_re);
        if i % 1024 == 1023 {
            let a = (f64::from(w) * (i + 1) as f64) as f32;
            (c, s) = (a.cos(), a.sin());
        } else {
            (c, s) = (nc, ns);
        }
    }
    re * re + im * im
}

/// Where the peak near `f` lies (cents, within ±`span`) and its power.
fn peak(x: &[f32], window: &[f32], f: f32, span: f32) -> (f32, f32) {
    let step = 4.0;
    let mut best = (0.0, 0.0);
    let mut cents = -span;
    while cents <= span {
        let p = power(x, window, f * (cents / 1200.0).exp2());
        if p > best.1 {
            best = (cents, p);
        }
        cents += step;
    }
    let at = |c: f32| power(x, window, f * (c / 1200.0).exp2());
    let (a, b, c) = (at(best.0 - step), best.1, at(best.0 + step));
    let den = a - 2.0 * b + c;
    let off = if den.abs() > 0.0 {
        0.5 * (a - c) / den
    } else {
        0.0
    };
    (best.0 + off.clamp(-1.0, 1.0) * step, b)
}

/// Partials 1 to [`PARTIALS`] (up to 4 kHz) of `x` near `n f`: where each lies (cents
/// against `n f`) and its power.
fn partials(x: &[f32], f: f32) -> Vec<(f32, f32)> {
    let n = x.len();
    let window: Vec<f32> = (0..n)
        .map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / n as f32).cos())
        .collect();
    (1..=PARTIALS)
        .map(|partial| f * partial as f32)
        .filter(|target| *target <= 4_000.0)
        .map(|target| peak(x, &window, target, 60.0))
        .collect()
}

/// The mean of `cents` by `power`.
fn weighted(pairs: impl Iterator<Item = (f32, f32)>) -> f32 {
    let (sum, weight) = pairs.fold((0.0, 0.0), |(s, w), (c, p)| (s + c * p, w + p));
    if weight > 0.0 { sum / weight } else { 0.0 }
}

struct Row {
    label: String,
    attack: f32,
    ring_fundamental: f32,
    ring: f32,
}

fn audit(set: Option<PluckSet>, instrument: GuitarModel) -> Vec<Row> {
    let model = instrument.strings();
    let bank = set.map(|set| PluckBank::shared(set, RATE as u32).expect("the pluck set"));
    let name = set.map_or_else(|| format!("{instrument:?} computed"), |s| format!("{s:?}"));
    let mut rows = Vec::new();
    for &key in opens(instrument) {
        let open = frequency(key, 0.0);
        for fret in FRETS {
            for velocity in VELOCITIES {
                let hz = open * (f32::from(fret) / 12.0).exp2();
                let mut voice = StringVoice::new(RATE, 20.0, model);
                voice.set_open(open);
                let lead = match bank.as_ref().and_then(|b| b.choose(open, fret, velocity)) {
                    Some((pluck, amplitude, speed)) => {
                        voice.pluck_recorded_onset(
                            hz,
                            amplitude,
                            speed,
                            pluck,
                            PluckColour::default(),
                        );
                        PRE_SECONDS
                    }
                    None if bank.is_some() => continue,
                    None => {
                        voice.pluck(Pluck {
                            frequency: hz,
                            velocity,
                            attack: Attack::Pick,
                            palm_mute: false,
                            dead: false,
                            harmonic: false,
                        });
                        0.0
                    }
                };
                let frames = ((lead + RING.1) * RATE) as usize;
                let mut out = vec![0.0_f32; frames.div_ceil(BLOCK) * BLOCK];
                for block in out.chunks_mut(BLOCK) {
                    voice.render(block);
                }
                let span = |(from, to): (f32, f32)| {
                    &out[((lead + from) * RATE) as usize..((lead + to) * RATE) as usize]
                };
                let early = partials(span(ATTACK), hz);
                let late = partials(span(RING), hz);
                // The attack against the string it starts: each partial against the same
                // partial ringing, by the attack's power.
                let attack = weighted(early.iter().zip(&late).map(|(e, l)| (e.0 - l.0, e.1)));
                let ring_fundamental = late.first().map_or(0.0, |p| p.0);
                let ring = weighted(late.iter().copied());
                rows.push(Row {
                    label: format!("{name:<16} key {key:>2} fret {fret:>2} vel {velocity:.2}"),
                    attack,
                    ring_fundamental,
                    ring,
                });
            }
        }
    }
    rows
}

fn main() {
    let wanted: Vec<String> = std::env::args().skip(1).collect();
    let mut jobs: Vec<(Option<PluckSet>, GuitarModel)> = PluckSet::ALL
        .into_iter()
        .map(|set| (Some(set), set.instrument()))
        .collect();
    for instrument in [GuitarModel::Electric, GuitarModel::Bass, GuitarModel::Steel] {
        jobs.push((None, instrument));
    }
    jobs.retain(|(set, instrument)| {
        let name = set.map_or_else(|| format!("{instrument:?}"), |s| format!("{s:?}"));
        wanted.is_empty() || wanted.iter().any(|w| name.eq_ignore_ascii_case(w))
    });
    let results: Vec<(String, Vec<Row>)> = std::thread::scope(|scope| {
        let handles: Vec<_> = jobs
            .iter()
            .map(|&(set, instrument)| {
                scope.spawn(move || {
                    let name = set
                        .map_or_else(|| format!("{instrument:?} computed"), |s| format!("{s:?}"));
                    (name, audit(set, instrument))
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    println!(
        "{:<18} {:>8} {:>8} {:>8} {:>8} {:>8} {:>8}",
        "set", "attack", "|att|max", "ring f1", "ring", "|ring|max", "notes"
    );
    let mut all: Vec<&Row> = Vec::new();
    for (name, rows) in &results {
        let mean = |f: fn(&Row) -> f32| rows.iter().map(f).sum::<f32>() / rows.len() as f32;
        let most = |f: fn(&Row) -> f32| rows.iter().map(|r| f(r).abs()).fold(0.0, f32::max);
        println!(
            "{:<18} {:>+8.1} {:>8.1} {:>+8.1} {:>+8.1} {:>8.1} {:>8}",
            name,
            mean(|r| r.attack),
            most(|r| r.attack),
            mean(|r| r.ring_fundamental),
            mean(|r| r.ring),
            most(|r| r.ring),
            rows.len()
        );
        all.extend(rows);
    }
    if std::env::var_os("AUDIT_ALL").is_some() {
        for row in &all {
            println!(
                "{}  {:>+6.1} {:>+6.1} {:>+6.1}",
                row.label, row.attack, row.ring_fundamental, row.ring
            );
        }
    }
    all.sort_by(|a, b| {
        let worst = |r: &Row| r.attack.abs().max(r.ring.abs());
        worst(a).total_cmp(&worst(b))
    });
    println!("\nworst notes (cents: attack heard, ring fundamental, ring heard):");
    for row in all.iter().rev().take(25).rev() {
        println!(
            "{}  {:>+6.1} {:>+6.1} {:>+6.1}",
            row.label, row.attack, row.ring_fundamental, row.ring
        );
    }
}
