//! A string struck with a recorded pluck: the whole pluck goes in, however many periods it
//! lasts, the string behaves as one fixed filter of it (so a pluck taken from a recording
//! by dividing by the string's response plays that recording back), and the pluck's direct
//! part is heard once beside the string, never ringing in it.

#![allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]
// Integration tests are separate crates and see all of the library's dependencies.
#![allow(unused_crate_dependencies)]

use gscore_guitar::{Attack, GuitarModel, Pluck, StringModel, StringVoice};

const RATE: f32 = 48_000.0;
const BLOCK: usize = 64;
/// The low E of a bass: one period is about 1165 samples.
const LOW_E: f32 = 41.2;

fn model() -> StringModel {
    GuitarModel::Bass.strings()
}

/// The voice struck with `excitation` and `direct`, rendered for `frames`.
fn played(excitation: &[f32], direct: &[f32], frames: usize) -> Vec<f32> {
    let mut voice = StringVoice::new(RATE, 25.0, model());
    voice.set_open(LOW_E);
    voice.pluck_recorded(LOW_E, 1.0, excitation, direct);
    let mut out = vec![0.0_f32; frames];
    for block in out.chunks_mut(BLOCK) {
        voice.render(block);
    }
    out
}

fn rms(samples: &[f32]) -> f32 {
    (samples.iter().map(|x| x * x).sum::<f32>() / samples.len().max(1) as f32).sqrt()
}

/// A pluck of one click `at` samples in (after silence).
fn click_at(at: usize) -> Vec<f32> {
    let mut pluck = vec![0.0_f32; at + 1];
    pluck[at] = 1.0;
    pluck
}

#[test]
fn a_recorded_pluck_goes_in_whole_and_the_string_is_one_fixed_filter_of_it() {
    // A click anywhere in the pluck - within the first period, or three periods in after
    // silence - is answered the same, only later. (A strike used to be cut to one period,
    // and a quiet start made the string switch itself off as silent.) The first 2 ms of a
    // pluck fade in, so the clicks come after them.
    let frames = 48_000;
    let first = played(&click_at(100), &[], frames + 4_000);
    for at in [300, 1_200, 3_500] {
        let at = at - 100;
        let later = played(&click_at(at + 100), &[], frames + 4_000);
        let difference: Vec<f32> = (0..frames).map(|i| later[i + at] - first[i]).collect();
        assert!(rms(&first[..frames]) > 1e-4, "the click sounds");
        assert!(
            rms(&difference) < 1e-6 * rms(&first[..frames]),
            "a click {at} samples in: {} against {}",
            rms(&difference),
            rms(&first[..frames])
        );
    }
}

#[test]
fn a_recorded_pluck_adds_up() {
    // Two plucks played together sound as the two played apart, added: what lets a pluck
    // be taken from a recording by dividing by the string's response.
    let mut seed = 0x2468_ace1_u32;
    let mut noise = || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as f32 / u32::MAX as f32 - 0.5
    };
    let a: Vec<f32> = (0..2_000).map(|_| noise()).collect();
    let b: Vec<f32> = (0..2_000).map(|_| noise()).collect();
    let both: Vec<f32> = a.iter().zip(&b).map(|(x, y)| x + y).collect();
    let frames = 24_000;
    let (pa, pb, pab) = (
        played(&a, &[], frames),
        played(&b, &[], frames),
        played(&both, &[], frames),
    );
    let difference: Vec<f32> = (0..frames).map(|i| pa[i] + pb[i] - pab[i]).collect();
    // Within float rounding (about -63 dB here).
    assert!(rms(&difference) < 2e-3 * rms(&pab), "{}", rms(&difference));
}

#[test]
fn the_direct_part_is_heard_once_and_never_rings_in_the_string() {
    // A direct part alone (nothing for the string): it comes out once, as it is, and then
    // there is silence: it never went round the string.
    let direct: Vec<f32> = (0..960).map(|i| ((i as f32) * 0.37).sin() * 0.2).collect();
    let out = played(&[], &direct, 9_600);
    let heard = rms(&out[..960]);
    let sent = rms(&direct);
    assert!(
        (heard / sent - 1.0).abs() < 0.05,
        "heard as it is: {heard} against {sent}"
    );
    assert!(
        out[960..].iter().all(|x| x.abs() < 1e-6),
        "nothing after it"
    );
}

#[test]
fn a_computed_pluck_stops_a_recorded_plucks_direct_part() {
    let direct = vec![0.2_f32; 4_000];
    let mut voice = StringVoice::new(RATE, 25.0, model());
    voice.set_open(LOW_E);
    voice.pluck_recorded(LOW_E, 1.0, &[], &direct);
    let mut first = vec![0.0_f32; BLOCK];
    voice.render(&mut first);
    voice.pluck(Pluck {
        frequency: LOW_E,
        velocity: 0.0,
        attack: Attack::Pick,
        palm_mute: false,
        dead: false,
        harmonic: false,
    });
    let mut rest = vec![0.0_f32; 4_000];
    for block in rest.chunks_mut(BLOCK) {
        voice.render(block);
    }
    assert!(rms(&first) > 0.1, "the direct part played");
    assert!(
        rms(&rest) < 1e-3,
        "and stopped with the new pluck: {}",
        rms(&rest)
    );
}

#[test]
fn a_pluck_played_faster_keeps_its_note_on_time() {
    // A pluck carried to a higher note is played by the pitch ratio, lined up on its note
    // (PRE_SECONDS in, 1920 samples): twice as fast, a click 920 samples before the note
    // goes in 460 before it, the same as a click recorded there; the direct part alike.
    // (Not lined up, a carried pluck's note came early or late by up to 15 ms: uneven fast
    // runs, the owner heard, 2026-11-28.)
    let frames = 24_000;
    let mut voice = StringVoice::new(RATE, 25.0, model());
    voice.set_open(LOW_E);
    voice.pluck_recorded_at(LOW_E, 1.0, 2.0, &click_at(1_000), &click_at(1_000));
    let mut faster = vec![0.0_f32; frames];
    for block in faster.chunks_mut(BLOCK) {
        voice.render(block);
    }
    let sooner = played(&click_at(1_460), &click_at(1_460), frames);
    assert!(rms(&sooner) > 1e-4);
    // Played faster it is band-limited (its top would fold down), so it is not the same
    // click: they line up within a quarter of a millisecond (the low pass's own delay),
    // and are alike.
    let correlation = |lag: usize| -> f32 {
        faster
            .iter()
            .skip(lag)
            .zip(&sooner)
            .map(|(a, b)| a * b)
            .sum::<f32>()
    };
    let (lag, best) = (0..200)
        .map(|lag| (lag, correlation(lag)))
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .unwrap();
    assert!(lag <= 12, "the note {lag} samples late");
    let energy = |x: &[f32]| x.iter().map(|v| v * v).sum::<f32>().sqrt();
    let alike = best / (energy(&faster) * energy(&sooner));
    assert!(alike > 0.8, "alike: {alike}");
}

/// A smooth pluck of `length` samples (a low hump, nothing sharp in it).
fn smooth_pluck(length: usize) -> Vec<f32> {
    (0..length)
        .map(|i| {
            let x = i as f32 / length as f32;
            (std::f32::consts::PI * x).sin().powi(2) * (std::f32::consts::TAU * 3.0 * x).sin()
        })
        .collect()
}

/// The sharpest step in `samples` (its largest second difference) against its peak: a
/// smooth low note has next to none, a click is a large share of the peak.
fn sharpness(samples: &[f32]) -> f32 {
    let peak = samples.iter().fold(0.0_f32, |peak, x| peak.max(x.abs()));
    samples
        .windows(3)
        .map(|w| (w[2] - 2.0 * w[1] + w[0]).abs())
        .fold(0.0, f32::max)
        / peak.max(1e-9)
}

/// Clicks start well above this sharpness (a twentieth of the peak and more); the smooth
/// plucks here stay far below it.
const CLICK: f32 = 0.01;

/// A voice struck at `frets` (one after another, `gap` samples apart, carried at the
/// pitch ratio from the open string's pluck), then damped at `damp_at` if given.
fn sequence(frets: &[u8], gap: usize, damp_at: Option<usize>, frames: usize) -> Vec<f32> {
    let pluck = smooth_pluck(5_520);
    let mut voice = StringVoice::new(RATE, 25.0, model());
    voice.set_open(LOW_E);
    let mut out = vec![0.0_f32; frames];
    for (n, block) in out.chunks_mut(BLOCK).enumerate() {
        let at = n * BLOCK;
        if at.is_multiple_of(gap)
            && let Some(fret) = frets.get(at / gap)
        {
            let speed = (f32::from(*fret) / 12.0).exp2();
            voice.pluck_recorded_at(LOW_E * speed, 1.0, speed, &pluck, &[]);
        }
        if damp_at == Some(at) {
            voice.release(gscore_guitar::Release::Damped);
        }
        voice.render(block);
    }
    out
}

#[test]
fn a_ringing_string_struck_again_does_not_click() {
    // 2026-11-28 (the owner: recorded bass notes crackle): a strike scaled the loop's line
    // at once but not its filters, and the loop's length jumped to the new pitch under
    // the wave; both left a step going round the string, a click every period.
    let gap = 9_600;
    for frets in [[0_u8, 0], [0, 7], [7, 0]] {
        let out = sequence(&frets, gap, None, 2 * gap);
        let sharp = sharpness(&out[gap..]);
        assert!(sharp < CLICK, "{frets:?}: {sharp}");
    }
}

#[test]
fn a_slow_pluck_is_never_cut_off() {
    // A low B takes the E string's pluck at about 0.75 of its speed: longer than the room
    // a pluck had, so it was cut off (a click at every such note).
    let pluck = smooth_pluck(5_520);
    let mut voice = StringVoice::new(RATE, 25.0, model());
    voice.set_open(30.87);
    voice.pluck_recorded_at(30.87, 1.0, 30.87 / LOW_E, &pluck, &pluck);
    let mut out = vec![0.0_f32; 24_000];
    for block in out.chunks_mut(BLOCK) {
        voice.render(block);
    }
    let sharp = sharpness(&out);
    assert!(sharp < CLICK, "{sharp}");
}

#[test]
fn a_damped_end_does_not_click() {
    // The loop's gain fell in a few steps, one a block, and each left a step in the wave.
    let out = sequence(&[0], 48_000, Some(9_600), 19_200);
    let sharp = sharpness(&out[9_600..]);
    assert!(sharp < CLICK, "{sharp}");
}
