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
    // runs, 2026-11-28.)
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
    // 2026-11-28 (recorded bass notes crackled): a strike scaled the loop's line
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

/// Where `out`'s attack is (seconds): where its 1 ms envelope first reaches a fifth of its
/// peak between `from` and `until` seconds.
fn attack_at(out: &[f32], from: f32, until: f32) -> f32 {
    let smooth = 48;
    let start = (from * RATE) as usize;
    let end = ((until * RATE) as usize).min(out.len().saturating_sub(smooth));
    let envelope: Vec<f32> = (start..end)
        .map(|at| {
            out[at..at + smooth]
                .iter()
                .fold(0.0_f32, |m, x| m.max(x.abs()))
        })
        .collect();
    let peak = envelope.iter().fold(0.0_f32, |m, x| m.max(*x));
    let at = envelope.iter().position(|x| *x >= 0.2 * peak).unwrap();
    (start + at) as f32 / RATE
}

#[test]
fn a_live_recorded_pluck_is_heard_at_once() {
    // A note played live (a MIDI input) is struck with the variant's recorded pluck too,
    // but cannot start early: its attack comes within a few ms, not 40 ms later.
    use gscore_guitar::{PluckBank, PluckSet};
    let bank = PluckBank::load(PluckSet::BassFinger, RATE as u32).unwrap();
    let (pluck, amplitude, speed) = bank.choose(41.2, 0, 0.62).unwrap();
    let mut voice = StringVoice::new(RATE, 25.0, PluckSet::BassFinger.instrument().strings());
    voice.set_open(41.2);
    voice.pluck_recorded_live(
        41.2,
        amplitude,
        speed,
        pluck,
        gscore_guitar::PluckColour::default(),
    );
    let mut out = vec![0.0_f32; 9_600];
    for block in out.chunks_mut(BLOCK) {
        voice.render(block);
    }
    let attack = attack_at(&out, 0.0, 0.06);
    assert!(attack < 0.008, "attack at {:.1} ms", attack * 1000.0);
}

#[test]
fn every_string_of_a_variant_takes_a_recorded_pluck_never_a_computed_one() {
    // 2026-11-29: a variant sounds the same throughout, on a 7-string guitar's low B
    // or a 6-string bass's high C as well: their notes take the nearest recorded string's
    // pluck, retuned (never cut off by the room a pluck has).
    use gscore_guitar::{PluckBank, PluckSet};
    for (set, opens) in [
        (
            PluckSet::ElectricPick,
            &[46.25, 61.74, 82.41, 329.63, 440.0][..],
        ),
        (PluckSet::SteelPick, &[61.74, 82.41, 329.63][..]),
        (PluckSet::BassFinger, &[23.12, 30.87, 98.0, 130.81][..]),
        (PluckSet::BassPick, &[30.87, 130.81][..]),
    ] {
        let bank = PluckBank::load(set, RATE as u32).unwrap();
        for &open in opens {
            for fret in [0_u8, 7, 15, 24] {
                let (_, amplitude, speed) = bank
                    .choose(open, fret, 0.62)
                    .unwrap_or_else(|| panic!("{set:?} {open} Hz fret {fret}: no recorded pluck"));
                assert!(amplitude.is_finite() && amplitude > 0.0);
                assert!(
                    (0.25..=4.0).contains(&speed),
                    "{set:?} {open} fret {fret}: {speed}"
                );
            }
        }
    }
}

#[test]
fn a_five_string_bass_low_b_plays_its_own_recorded_plucks() {
    // 2026-11-29: the low B sounded artificial. Its passes were recorded (after the
    // tab in bass1 01 and 02) but not cut into the sets, so a B note took the E string's
    // pluck slowed down by a fourth. Now each set has the B string itself.
    use gscore_guitar::{PluckBank, PluckSet};
    for set in [PluckSet::BassFinger, PluckSet::BassPick] {
        let bank = PluckBank::load(set, RATE as u32).unwrap();
        for (fret, velocity) in [(0_u8, 0.37), (0, 0.87), (5, 0.62)] {
            let (_, amplitude, speed) = bank.choose(30.87, fret, velocity).unwrap();
            assert!(
                (speed - 1.0).abs() < 0.01,
                "{set:?} fret {fret}: the B string's own pluck, not one sped or slowed ({speed})"
            );
            assert!(amplitude.is_finite() && amplitude > 0.0);
        }
    }
}

#[test]
fn a_bass_keeps_its_highs_down_up_the_neck() {
    // 2026-12-25: a picked bass at frets 16 to 19 was heard harsh and bright. Its takes
    // reach fret 5 (pick) or 12 (fingers), and played up to an octave and a half faster
    // their highs moved up with them, the pick's own sound raised by up to 20 dB on top.
    use gscore_guitar::{PRE_SECONDS, PluckBank, PluckColour, PluckSet};
    let model = PluckSet::BassPick.instrument().strings();
    let from = (PRE_SECONDS * RATE) as usize;
    let highs = |bank: &PluckBank, open: f32, fret: u8| {
        let (pluck, amplitude, speed) = bank.choose(open, fret, 0.75).unwrap();
        let colour = PluckColour {
            tone: bank.tone(bank.fret_for(open, fret, 0.75), 0.75, pluck, speed),
            ..PluckColour::default()
        };
        let mut voice = StringVoice::new(RATE, 25.0, model);
        voice.set_open(open);
        let frequency = open * (f32::from(fret) / 12.0).exp2();
        voice.pluck_recorded_onset(frequency, amplitude, speed, pluck, colour);
        let mut out = vec![0.0_f32; from + 9_600];
        for block in out.chunks_mut(BLOCK) {
            voice.render(block);
        }
        let heard = &out[from..];
        // The level of 1.5-8 kHz against the whole note, dB (a Hann window).
        let (mut top, mut all) = (0.0_f32, 0.0_f32);
        for step in 6..320_u16 {
            let hz = f32::from(step) * 25.0;
            let turn = std::f32::consts::TAU * hz / RATE;
            let (mut re, mut im) = (0.0_f32, 0.0_f32);
            for (n, x) in heard.iter().enumerate() {
                let share = n as f32 / heard.len() as f32;
                let hann = 0.5 - 0.5 * (std::f32::consts::TAU * share).cos();
                let (sin, cos) = (turn * n as f32).sin_cos();
                re += x * hann * cos;
                im += x * hann * sin;
            }
            let power = re * re + im * im;
            all += power;
            if hz >= 1_500.0 {
                top += power;
            }
        }
        10.0 * (top / all).log10()
    };
    for set in [PluckSet::BassPick, PluckSet::BassFinger] {
        let bank = PluckBank::load(set, RATE as u32).unwrap();
        for open in [36.71, 55.0, 73.42] {
            for fret in [12_u8, 15, 17, 19] {
                let high = highs(&bank, open, fret);
                // (Before: up to -4; now -15 at most.)
                assert!(
                    high < -14.0,
                    "{set:?} {open} Hz fret {fret}: highs {high:.1} dB under the note"
                );
            }
        }
    }
}

#[test]
fn every_recorded_pluck_has_its_attack_on_its_note() {
    // 2026-11-28: cut from the recordings by a plain threshold, many plucks came 5 to 40 ms
    // after their nominal attack: straight sixteenths sounded uneven. Each pluck's attack
    // is measured as its set loads, and playback lines it up on it. A soft pluck that
    // swells slowly cannot be placed as closely (its attack is no clear point).
    use gscore_guitar::{PRE_SECONDS, PluckBank, PluckSet};
    let mut offs = Vec::new();
    for (set, opens) in [
        (
            PluckSet::ElectricPick,
            &[82.41, 110.0, 146.83, 196.0, 246.94, 329.63][..],
        ),
        (PluckSet::BassPick, &[30.87, 41.2, 55.0, 73.42, 98.0][..]),
        (PluckSet::BassFinger, &[30.87, 41.2, 55.0, 73.42, 98.0][..]),
        (
            PluckSet::SteelPick,
            &[82.41, 110.0, 146.83, 196.0, 246.94, 329.63][..],
        ),
        (PluckSet::SteelFinger, &[82.41, 146.83, 246.94][..]),
    ] {
        let bank = PluckBank::load(set, RATE as u32).unwrap();
        let model = set.instrument().strings();
        for &open in opens {
            for fret in [0_u8, 5, 12] {
                for velocity in [0.37, 0.62, 0.87] {
                    let (pluck, amplitude, speed) = bank.choose(open, fret, velocity).unwrap();
                    let mut voice = StringVoice::new(RATE, 25.0, model);
                    voice.set_open(open);
                    voice.pluck_recorded_onset(
                        open * (f32::from(fret) / 12.0).exp2(),
                        amplitude,
                        speed,
                        pluck,
                        gscore_guitar::PluckColour::default(),
                    );
                    let mut out = vec![0.0_f32; 9_600];
                    for block in out.chunks_mut(BLOCK) {
                        voice.render(block);
                    }
                    let late =
                        attack_at(&out, PRE_SECONDS - 0.010, PRE_SECONDS + 0.080) - PRE_SECONDS;
                    // A fret whose own take is rough plays another fret's take at another
                    // speed (2026-12-02: the steel's high E at fret 5, soft, takes the open
                    // string's sped up five semitones; its compressed build-up reaches the
                    // attack's level about 10 ms early). Held to 12 ms, and not counted
                    // among the recorded plucks played as recorded.
                    let stand_in = (speed - 1.0).abs() > 0.01;
                    let limit = if stand_in { 0.012 } else { 0.008 };
                    assert!(
                        late.abs() < limit,
                        "{set:?} {open} Hz fret {fret} {velocity}: {:.1} ms off",
                        late * 1000.0
                    );
                    if !stand_in {
                        offs.push(late.abs());
                    }
                }
            }
        }
    }
    let close = offs.iter().filter(|off| **off < 0.003).count();
    assert!(
        close * 100 >= offs.len() * 95,
        "{close} of {} plucks within 3 ms",
        offs.len()
    );
}

#[test]
fn a_ringing_note_sounds_on_until_shortly_before_the_next() {
    // A pluck starts PRE_SECONDS before its note; on a vibrating string the old note rings
    // on until just before the new one (cut from the pluck's start, a fast run sounded
    // choppy, 2026-11-28), and the new note's attack is still on time.
    use gscore_guitar::PRE_SECONDS;
    let pluck = smooth_pluck(5_520);
    let mut voice = StringVoice::new(RATE, 25.0, model());
    voice.set_open(LOW_E);
    voice.pluck_recorded(LOW_E, 1.0, &pluck, &[]);
    let mut out = vec![0.0_f32; 24_000];
    let restrike = 9_600;
    for (n, block) in out.chunks_mut(BLOCK).enumerate() {
        if n * BLOCK == restrike {
            let fret = (5.0_f32 / 12.0).exp2();
            voice.pluck_recorded_at(LOW_E * fret, 2.0, fret, &pluck, &[]);
        }
        voice.render(block);
    }
    let before = rms(&out[restrike - 2_400..restrike]);
    let lead = (PRE_SECONDS * RATE) as usize;
    let still = rms(&out[restrike..restrike + lead - 960]);
    assert!(
        still > 0.7 * before,
        "the old note rings on: {still} against {before}"
    );
}

#[test]
fn a_lifted_pluck_rings_brighter_and_keeps_its_low_end() {
    // A strummed acoustic string leaves the pick brighter than a single aimed note
    // (2026-11-28): its pluck's highs are lifted by a shelf, the loop part and the direct
    // part alike, and the string rings on with them.
    use gscore_guitar::{LIFT_CORNER, PRE_SECONDS, PluckBank, PluckSet};
    let bank = PluckBank::load(PluckSet::SteelPick, RATE as u32).unwrap();
    let model = PluckSet::SteelPick.instrument().strings();
    let (pluck, amplitude, speed) = bank.choose(146.83, 0, 0.62).unwrap();
    let play = |lift: f32| {
        let mut voice = StringVoice::new(RATE, 25.0, model);
        voice.set_open(146.83);
        voice.pluck_recorded_onset(
            146.83,
            amplitude,
            speed,
            pluck,
            gscore_guitar::PluckColour {
                lift,
                ..Default::default()
            },
        );
        let mut out = vec![0.0_f32; 48_000];
        for block in out.chunks_mut(BLOCK) {
            voice.render(block);
        }
        out
    };
    // The level of `out` from 0.05 to 0.22 s after the note between `low` and `high` Hz:
    // every bin there (the overtones up high are stretched off the harmonic series).
    let band = |out: &[f32], low: f32, high: f32| {
        const LENGTH: usize = 8_192;
        let from = ((PRE_SECONDS + 0.05) * RATE) as usize;
        let part = &out[from..from + LENGTH];
        let step = RATE / LENGTH as f32;
        let mut power = 0.0_f64;
        let mut f = low;
        while f < high {
            let w = std::f64::consts::TAU * f64::from(f) / f64::from(RATE);
            let (mut re, mut im) = (0.0, 0.0);
            for (i, &x) in part.iter().enumerate() {
                let hann = 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / LENGTH as f64).cos();
                re += f64::from(x) * hann * (w * i as f64).cos();
                im += f64::from(x) * hann * (w * i as f64).sin();
            }
            power += re * re + im * im;
            f += step;
        }
        10.0 * power.max(1e-30).log10() as f32
    };
    let (plain, lifted) = (play(0.0), play(6.0));
    // Well above the shelf's corner, the lift's 6 dB.
    let (low, high) = (1.25 * LIFT_CORNER, 2.2 * LIFT_CORNER);
    let highs = band(&lifted, low, high) - band(&plain, low, high);
    let lows = band(&lifted, 100.0, 500.0) - band(&plain, 100.0, 500.0);
    assert!((4.5..7.5).contains(&highs), "highs {highs:.1} dB");
    assert!(lows.abs() < 1.0, "lows {lows:.1} dB");
}

#[test]
fn stroke_air_is_heard_once_beside_the_pluck() {
    // A stroke's air goes in with its first string's pluck: heard once, as it is, lined up
    // as the pluck is, never ringing in the string.
    use gscore_guitar::{PluckBank, PluckSet};
    let bank = PluckBank::load(PluckSet::SteelPick, RATE as u32).unwrap();
    let model = PluckSet::SteelPick.instrument().strings();
    let (pluck, amplitude, speed) = bank.choose(82.41, 0, 0.62).unwrap();
    let air: Vec<f32> = (0..9_600)
        .map(|i| if i == 2_400 { 0.5 } else { 0.0 })
        .collect();
    let play = |with_air: bool| {
        let mut voice = StringVoice::new(RATE, 25.0, model);
        voice.set_open(82.41);
        voice.pluck_recorded_onset(
            82.41,
            amplitude,
            speed,
            pluck,
            gscore_guitar::PluckColour::default(),
        );
        if with_air {
            voice.add_air(&air, 2.0);
        }
        let mut out = vec![0.0_f32; 24_000];
        for block in out.chunks_mut(BLOCK) {
            voice.render(block);
        }
        out
    };
    let (with, without) = (play(true), play(false));
    let difference: Vec<f32> = with.iter().zip(&without).map(|(a, b)| a - b).collect();
    let (at, peak) = difference
        .iter()
        .enumerate()
        .fold((0, 0.0_f32), |best, (i, x)| {
            if x.abs() > best.1 { (i, x.abs()) } else { best }
        });
    assert_eq!(at, 2_400, "lined up as the pluck");
    assert!(peak > 0.5, "heard: {peak}");
    assert!(rms(&difference[9_600..]) < 1e-6, "once");
}

/// A palm mute between two takes (the palm-mute knob's blend): each take plays at its
/// amplitude, lined up on its own attack, and the two add up. With one take's amplitude 0
/// the other plays as it does alone.
#[test]
fn two_palm_takes_add_up() {
    let take = |excitation: Vec<f32>, direct: Vec<f32>| gscore_guitar::RecordedPluck {
        excitation,
        direct,
        onset: gscore_guitar::PRE_SECONDS * RATE,
        sped_top: 2.0 * gscore_guitar::LOOP_TOP,
        ..gscore_guitar::RecordedPluck::default()
    };
    let at = (gscore_guitar::PRE_SECONDS * RATE) as usize;
    let a = take(click_at(at), smooth_pluck(4_000));
    let b = take(click_at(at + 10), click_at(at + 300));
    let render = |strike: &dyn Fn(&mut StringVoice)| {
        let mut voice = StringVoice::new(RATE, 25.0, model());
        voice.set_open(LOW_E);
        strike(&mut voice);
        let mut out = vec![0.0_f32; 24_000];
        for block in out.chunks_mut(BLOCK) {
            voice.render(block);
        }
        out
    };
    let colour = gscore_guitar::PluckColour::default();
    let one = |pluck: &gscore_guitar::RecordedPluck, amplitude: f32| {
        render(&|voice: &mut StringVoice| {
            voice.pluck_recorded_onset_palm(LOW_E, amplitude, 1.0, pluck, colour);
        })
    };
    let pair = |first: f32, second: f32| {
        render(&|voice: &mut StringVoice| {
            voice.pluck_recorded_onset_palm_pair(LOW_E, 1.0, [(&a, first), (&b, second)], colour);
        })
    };
    let alone = one(&a, 0.8);
    let only_a = pair(0.8, 0.0);
    assert!(alone.iter().zip(&only_a).all(|(x, y)| (x - y).abs() < 1e-6));
    let alone = one(&b, 0.6);
    let only_b = pair(0.0, 0.6);
    assert!(alone.iter().zip(&only_b).all(|(x, y)| (x - y).abs() < 1e-6));
    // Both: the sum of each alone (the string and the direct parts are linear).
    let both = pair(0.8, 0.6);
    let sum: Vec<f32> = one(&a, 0.8)
        .iter()
        .zip(&one(&b, 0.6))
        .map(|(x, y)| x + y)
        .collect();
    let error = both
        .iter()
        .zip(&sum)
        .map(|(x, y)| (x - y).abs())
        .fold(0.0_f32, f32::max);
    let peak = sum.iter().map(|x| x.abs()).fold(0.0_f32, f32::max);
    assert!(peak > 1e-3 && error < 1e-3 * peak, "{error} of {peak}");
}
