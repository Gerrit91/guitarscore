//! How in tune a note plays: its attack against the string it starts, and the pitch it
//! rings with. Shared by the tuning audit (`examples/tuning_audit.rs`) and the test that
//! holds every note of every set in tune (`tests/test_tuning.rs`). Allocates; never on the audio thread.
//!
//! The pitch the ear follows is not a stiff string's fundamental: its partials lie ever
//! sharper of the harmonics, and a pluck's strong ones (the 3rd to 5th) decide. So a note
//! is measured on its partials 1 to [`PARTIALS`] (up to 4 kHz), each against `n` times the
//! pitch, averaged by power.

use crate::{PRE_SECONDS, PluckColour, RecordedPluck, StringModel, StringVoice};

/// The attack: the first seconds after the onset (at 170 BPM an eighth note is 176 ms, so
/// most of a fast chug), but at least [`PERIODS`] periods of the note: a low bass note's
/// partials lie 27-55 Hz apart, and a shorter window cannot tell them apart (the computed
/// bass, which brings nothing of its own, read up to 5 cents off in 120 ms).
pub const ATTACK: (f32, f32) = (0.0, 0.12);
/// The fewest periods of its note the attack is measured over.
pub const PERIODS: f32 = 6.0;
/// The ring: seconds after the onset.
pub const RING: (f32, f32) = (0.3, 0.55);
/// How many partials are measured.
pub const PARTIALS: usize = 6;
/// The highest partial measured, Hz.
const TOP: f32 = 4_000.0;
/// How far from its harmonic a partial is looked for, cents, and in what steps.
const SPAN: f32 = 60.0;
const STEP: f32 = 4.0;

/// How in tune one note played (cents).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NoteTuning {
    /// The attack against the same note ringing: each partial against itself ringing, by
    /// its power in the attack (what the pluck brings: a recorded take's own intonation
    /// and pitch glide).
    pub attack: f32,
    /// The ringing fundamental against the note's pitch.
    pub fundamental: f32,
    /// The ringing note's heard pitch: its partials against the harmonics of the note's
    /// pitch, by power.
    pub heard: f32,
}

/// How a note is struck for [`measure`].
#[derive(Debug, Clone, Copy)]
pub enum Strike<'a> {
    /// The computed strike at this velocity.
    Computed(f32),
    /// A recorded pluck, its amplitude and speed (as [`crate::PluckBank::choose`] gives
    /// them).
    Recorded(&'a RecordedPluck, f32, f32),
    /// A recorded palm mute (a palm-mute set's take), on a string muted as the model's
    /// palm-mute knob says.
    RecordedPalm(&'a RecordedPluck, f32, f32),
}

/// Plays a note at `frequency` on a string of `model` open at `open` (Hz), struck as
/// `strike`, and measures it (sample rate `rate`). Returns `None` for silence or
/// a rate outside the voice's supported range (8–384 kHz).
pub fn measure(
    model: StringModel,
    open: f32,
    frequency: f32,
    strike: Strike<'_>,
    rate: f32,
) -> Option<NoteTuning> {
    // The analysis windows and the voice must use exactly the same clock.
    if !(8_000.0..=384_000.0).contains(&rate) {
        return None;
    }
    let mut voice = StringVoice::new(rate, 20.0, model);
    voice.set_open(open);
    let lead = match strike {
        Strike::Recorded(pluck, amplitude, speed) => {
            voice.pluck_recorded_onset(frequency, amplitude, speed, pluck, PluckColour::default());
            PRE_SECONDS
        }
        Strike::RecordedPalm(pluck, amplitude, speed) => {
            voice.pluck_recorded_onset_palm(
                frequency,
                amplitude,
                speed,
                pluck,
                PluckColour::default(),
            );
            PRE_SECONDS
        }
        Strike::Computed(velocity) => {
            voice.pluck(crate::Pluck {
                frequency,
                velocity,
                attack: crate::Attack::Pick,
                palm_mute: false,
                dead: false,
                harmonic: false,
            });
            0.0
        }
    };
    let frames = ((lead + RING.1) * rate) as usize;
    let mut out = vec![0.0_f32; frames.div_ceil(64).saturating_mul(64)];
    for block in out.chunks_mut(64) {
        voice.render(block);
    }
    let span = |(from, to): (f32, f32)| {
        let at = |seconds: f32| ((lead + seconds) * rate) as usize;
        out.get(at(from)..at(to)).unwrap_or_default()
    };
    let attack_end = ATTACK.1.max(PERIODS / frequency.max(1.0)).min(RING.0);
    let early = partials(span((ATTACK.0, attack_end)), frequency, rate);
    let late = partials(span(RING), frequency, rate);
    if late.is_empty() || late.iter().all(|(_, power)| *power <= 0.0) {
        return None;
    }
    let attack = weighted(
        early
            .iter()
            .zip(&late)
            .map(|(early, late)| (early.0 - late.0, early.1)),
    );
    Some(NoteTuning {
        attack,
        fundamental: late.first().map_or(0.0, |partial| partial.0),
        heard: weighted(late.iter().copied()),
    })
}

/// Partials 1 to [`PARTIALS`] (up to [`TOP`]) of `x` near `n f`: where each lies (cents
/// against `n f`) and its power.
fn partials(x: &[f32], f: f32, rate: f32) -> Vec<(f32, f32)> {
    let n = x.len().max(1) as f32;
    let windowed: Vec<f32> = x
        .iter()
        .enumerate()
        .map(|(i, v)| v * (0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / n).cos()))
        .collect();
    (1..=PARTIALS)
        .map(|partial| f * partial as f32)
        .filter(|target| *target <= TOP)
        .map(|target| peak(&windowed, target, rate))
        .collect()
}

/// The power of the (windowed) `x` at `f` Hz.
fn power(x: &[f32], f: f32, rate: f32) -> f32 {
    let w = std::f64::consts::TAU * f64::from(f) / f64::from(rate);
    let (step_cos, step_sin) = (w.cos(), w.sin());
    let (mut cos, mut sin) = (1.0_f64, 0.0_f64);
    let (mut re, mut im) = (0.0_f64, 0.0_f64);
    for value in x {
        let value = f64::from(*value);
        re += value * cos;
        im += value * sin;
        (cos, sin) = (
            cos * step_cos - sin * step_sin,
            cos * step_sin + sin * step_cos,
        );
    }
    (re * re + im * im) as f32
}

/// Where the peak near `f` lies (cents, within ±[`SPAN`]) and its power.
fn peak(x: &[f32], f: f32, rate: f32) -> (f32, f32) {
    let at = |cents: f32| power(x, f * (cents / 1200.0).exp2(), rate);
    let mut best = (0.0, at(0.0));
    let mut cents = -SPAN;
    while cents <= SPAN {
        let p = at(cents);
        if p > best.1 {
            best = (cents, p);
        }
        cents += STEP;
    }
    let (a, b, c) = (at(best.0 - STEP), best.1, at(best.0 + STEP));
    let curve = a - 2.0 * b + c;
    let off = if curve.abs() > f32::MIN_POSITIVE {
        (0.5 * (a - c) / curve).clamp(-1.0, 1.0)
    } else {
        0.0
    };
    (best.0 + off * STEP, b)
}

/// The mean of the cents by their power.
fn weighted(pairs: impl Iterator<Item = (f32, f32)>) -> f32 {
    let (sum, weight) = pairs.fold((0.0, 0.0), |(sum, weight), (cents, power)| {
        (sum + cents * power, weight + power)
    });
    if weight > 0.0 { sum / weight } else { 0.0 }
}
