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
    // and a quiet start made the string switch itself off as silent.)
    let frames = 48_000;
    let first = played(&click_at(0), &[], frames + 4_000);
    for at in [300, 1_200, 3_500] {
        let later = played(&click_at(at), &[], frames + 4_000);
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
fn a_pluck_played_faster_goes_in_sooner() {
    // A pluck carried to a higher note is played by the pitch ratio: twice as fast, a click
    // 1000 samples in goes into the string 500 samples in, the same as a click recorded
    // there; the direct part alike.
    let frames = 24_000;
    let mut voice = StringVoice::new(RATE, 25.0, model());
    voice.set_open(LOW_E);
    voice.pluck_recorded_at(LOW_E, 1.0, 2.0, &click_at(1_000), &click_at(1_000));
    let mut faster = vec![0.0_f32; frames];
    for block in faster.chunks_mut(BLOCK) {
        voice.render(block);
    }
    let sooner = played(&click_at(500), &click_at(500), frames);
    let difference: Vec<f32> = faster.iter().zip(&sooner).map(|(a, b)| a - b).collect();
    assert!(rms(&sooner) > 1e-4);
    assert!(
        rms(&difference) < 1e-5 * rms(&sooner),
        "{} against {}",
        rms(&difference),
        rms(&sooner)
    );
}
