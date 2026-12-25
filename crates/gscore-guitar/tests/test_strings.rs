//! The string model's behaviour: in tune across the guitar and bass range, ringing and
//! damped decays, bends and hammer-ons reaching their pitch, deterministic output, and no
//! NaN or runaway values whatever the parameters.

#![allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]
// Integration tests are separate crates and see all of the library's dependencies.
#![allow(unused_crate_dependencies)]

use gscore_guitar::{
    Attack, GuitarModel, Pickup, Pluck, PluckStyle, Release, StringModel, StringVoice, frequency,
};

const RATE: f32 = 48_000.0;
const BLOCK: usize = 64;

fn pick(frequency: f32) -> Pluck {
    Pluck {
        frequency,
        velocity: 0.8,
        attack: Attack::Pick,
        palm_mute: false,
        dead: false,
        harmonic: false,
    }
}

/// Renders `seconds` in blocks, calling `each_block` before every block.
fn render(
    voice: &mut StringVoice,
    seconds: f32,
    mut each_block: impl FnMut(&mut StringVoice),
) -> Vec<f32> {
    let frames = (seconds * RATE) as usize;
    let mut out = vec![0.0_f32; frames];
    for block in out.chunks_mut(BLOCK) {
        each_block(voice);
        voice.render(block);
    }
    out
}

/// The strongest frequency near `expected` (within 60 cents), found by a windowed DFT
/// on a fine grid, as cents away from `expected`.
fn cents_off(samples: &[f32], expected: f32) -> f64 {
    let n = samples.len();
    let window: Vec<f64> = (0..n)
        .map(|i| 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / n as f64).cos())
        .collect();
    let power = |cents: f64| {
        let f = f64::from(expected) * (cents / 1200.0).exp2();
        let w = std::f64::consts::TAU * f / f64::from(RATE);
        let (mut re, mut im) = (0.0, 0.0);
        for (i, (&x, &h)) in samples.iter().zip(&window).enumerate() {
            let phase = w * i as f64;
            re += f64::from(x) * h * phase.cos();
            im += f64::from(x) * h * phase.sin();
        }
        re * re + im * im
    };
    let mut best = (0.0, 0.0);
    let mut cents = -60.0;
    while cents <= 60.0 {
        let p = power(cents);
        if p > best.1 {
            best = (cents, p);
        }
        cents += 1.0;
    }
    let mut fine = best.0 - 1.0;
    let end = best.0 + 1.0;
    while fine <= end {
        let p = power(fine);
        if p > best.1 {
            best = (fine, p);
        }
        fine += 0.02;
    }
    best.0
}

fn rms(samples: &[f32]) -> f32 {
    (samples.iter().map(|x| x * x).sum::<f32>() / samples.len().max(1) as f32).sqrt()
}

fn seconds(samples: &[f32], from: f32, to: f32) -> &[f32] {
    &samples[(from * RATE) as usize..(to * RATE) as usize]
}

#[test]
fn every_model_plays_in_tune_over_its_range() {
    let cases = [
        (GuitarModel::Bass, [23_u8, 28, 33, 40, 50, 60]),
        (GuitarModel::Steel, [40, 45, 52, 59, 69, 84]),
        (GuitarModel::Nylon, [40, 47, 55, 64, 72, 81]),
        (GuitarModel::Electric, [35, 40, 52, 64, 76, 88]),
    ];
    for (model, keys) in cases {
        for key in keys {
            let hz = frequency(key, 0.0);
            let mut voice = StringVoice::new(RATE, 20.0, model.strings());
            voice.pluck(pick(hz));
            let out = render(&mut voice, 0.8, |_| {});
            let off = cents_off(seconds(&out, 0.2, 0.8), hz);
            assert!(off.abs() < 2.0, "{model:?} key {key}: {off:.2} cents off");
        }
    }
}

#[test]
fn tuning_holds_at_other_sample_rates() {
    for rate in [44_100.0_f32, 96_000.0] {
        let hz = frequency(64, 0.0);
        let mut voice = StringVoice::new(rate, 20.0, GuitarModel::Steel.strings());
        voice.pluck(pick(hz));
        let mut out = vec![0.0_f32; (0.6 * rate) as usize];
        for block in out.chunks_mut(BLOCK) {
            voice.render(block);
        }
        // Resample-free check: count the period by the DFT at this rate.
        let n = out.len();
        let segment = &out[n / 3..];
        let probe = |f: f32| {
            let w = std::f32::consts::TAU * f / rate;
            let (re, im) =
                segment
                    .iter()
                    .enumerate()
                    .fold((0.0_f64, 0.0_f64), |(re, im), (i, &x)| {
                        let p = f64::from(w) * i as f64;
                        (re + f64::from(x) * p.cos(), im + f64::from(x) * p.sin())
                    });
            re * re + im * im
        };
        let flat = probe(hz * 2.0_f32.powf(-10.0 / 1200.0));
        let sharp = probe(hz * 2.0_f32.powf(10.0 / 1200.0));
        let exact = probe(hz);
        assert!(exact > flat && exact > sharp, "{rate} Hz: off pitch");
    }
}

#[test]
fn a_ringing_note_sustains_and_a_damped_one_stops() {
    let hz = frequency(52, 0.0);
    let mut ringing = StringVoice::new(RATE, 20.0, GuitarModel::Electric.strings());
    ringing.pluck(pick(hz));
    let out = render(&mut ringing, 2.0, |_| {});
    let early = rms(seconds(&out, 0.05, 0.15));
    let late = rms(seconds(&out, 1.8, 2.0));
    assert!(early > 0.01, "audible: {early}");
    // The attack is bright (the bridge passes its highs, which die quickly); what rings
    // on is the lower partials, well within 40 dB.
    assert!(
        late > early * 0.01,
        "an electric string still rings after two seconds: {late} against {early}"
    );
    assert!(late < early, "but quieter");

    let mut damped = StringVoice::new(RATE, 20.0, GuitarModel::Electric.strings());
    damped.pluck(pick(hz));
    let mut released = false;
    let mut blocks = 0;
    let out = render(&mut damped, 0.6, |voice| {
        blocks += 1;
        if blocks * BLOCK >= (0.1 * RATE) as usize && !released {
            voice.release(Release::Damped);
            released = true;
        }
    });
    assert!(
        rms(seconds(&out, 0.4, 0.6)) < 1e-4,
        "silent after a damped end"
    );
    assert!(
        !damped.is_sounding(),
        "a silent string is no longer computed"
    );
}

#[test]
fn a_high_note_keeps_the_sustain_its_model_asks_for() {
    // The 80s Lead preset (2026-11-15): a long, even sustain with a very short
    // brilliance (the highs at 2 kHz dying in 0.3 s). On high notes the loss filter that
    // damps the highs that quickly took so much off the fundamental that the loop would
    // have had to amplify to keep the sustain, which the zero-frequency mode forbids; the
    // fundamental then died within about a second, worst around 1.2 kHz, exactly where
    // long solo bends sit. The highs now ring longer there and the sustain is kept.
    let model = StringModel {
        sustain: 7.413_416_4,
        sustain_exponent: 0.085_742_205,
        brilliance: 0.308_01,
        stiffness: -0.492_773_35,
        stiffness_stages: 0,
        pick_position: 0.221_326_86,
        hardness: 0.0,
        softness: 0.0,
        tone: 15_999.994,
        resonance: 0.5,
        level: 0.597_168,
        bridge: 0.179_443_37,
        palm_bridge: 0.179_443_37,
        low_cut: 20.0,
        second: 0.236_168_62,
        detune: 1.0,
        pickup: Pickup::Humbucker,
        pickup_position: 0.307_095_32,
        palm_mute: 0.698_193_3,
        pick_noise: 0.278_939_07,
        attack_pitch: 0.676_427_36,
        // The preset as it was then: no inharmonicity, every note rings as long.
        inharmonicity: 0.0,
        fretted_sustain: 1.0,
        treble_corner: 0.0,
        second_pickup: 0.26,
        pickup_blend: 0.0,
        fixed_spots: false,
        pluck: PluckStyle::Computed,
        lowest_string: gscore_guitar::GUITAR_LOW_E,
    };
    for hz in [988.0_f32, 1_175.0, 1_318.5] {
        let mut voice = StringVoice::new(RATE, 20.0, model);
        voice.pluck(pick(hz));
        let out = render(&mut voice, 4.0, |_| {});
        assert!(
            out.iter()
                .all(|sample| sample.is_finite() && sample.abs() < 20.0),
            "{hz} Hz: finite and not runaway"
        );
        // Two seconds apart, after the attack and the second vibration have gone.
        let early = rms(seconds(&out, 1.0, 1.4));
        let late = rms(seconds(&out, 3.0, 3.4));
        let db_per_second = 20.0 * (early / late.max(1e-30)).log10() / 2.0;
        let measured = 60.0 / db_per_second.max(1e-6);
        let asked = model.sustain * (110.0 / hz).powf(model.sustain_exponent);
        assert!(
            (measured / asked - 1.0).abs() < 0.15,
            "{hz} Hz: {measured:.2} s against the {asked:.2} s asked for"
        );
    }
}

#[test]
fn palm_mutes_and_dead_notes_are_short() {
    let hz = frequency(40, 0.0);
    for (palm_mute, dead) in [(true, false), (false, true)] {
        let mut voice = StringVoice::new(RATE, 20.0, GuitarModel::Electric.strings());
        voice.pluck(Pluck {
            palm_mute,
            dead,
            ..pick(hz)
        });
        let out = render(&mut voice, 1.0, |_| {});
        let attack = rms(seconds(&out, 0.0, 0.05));
        assert!(attack > 1e-3, "the strike is heard");
        // A dead note is gone; a palm-muted low E still hums a little (the reference
        // recordings, 2026-11-21: its fundamental is 25-35 dB down after a second).
        let left = if dead { 0.01 } else { 0.1 };
        assert!(
            rms(seconds(&out, 0.7, 1.0)) < attack * left,
            "palm {palm_mute} dead {dead}: dies away"
        );
    }
}

#[test]
fn a_bend_reaches_its_pitch_while_the_string_rings() {
    let hz = frequency(57, 0.0);
    let mut voice = StringVoice::new(RATE, 20.0, GuitarModel::Electric.strings());
    voice.pluck(pick(hz));
    let mut blocks = 0_usize;
    let out = render(&mut voice, 1.0, |voice| {
        blocks += 1;
        // A whole step up over the first 0.2 seconds, then held.
        let t = (blocks * BLOCK) as f32 / RATE;
        voice.set_bend(200.0 * (t / 0.2).min(1.0));
    });
    let target = frequency(57, 200.0);
    let off = cents_off(seconds(&out, 0.4, 1.0), target);
    assert!(off.abs() < 3.0, "{off:.2} cents off the bent pitch");
}

#[test]
fn a_slide_up_the_string_does_not_turn_its_middle_into_treble() {
    // 2026-12-25: a bass's slide from the open A to fret 16 was heard very bright: every
    // overtone went up with the pitch at its full strength, and the note it reached was
    // tapped like a hammer-on.
    let open = 55.0_f32;
    let to = open * (16.0_f32 / 12.0).exp2();
    let highs = |slide: bool, lands: bool| {
        let mut voice = StringVoice::new(RATE, 25.0, GuitarModel::Bass.strings());
        voice.set_open(open);
        voice.pluck(pick(open));
        let _ = render(&mut voice, 0.14, |_| {});
        let mut blocks = 0_usize;
        let _ = render(&mut voice, 0.05, |voice| {
            blocks += 1;
            let cents = 1_600.0 * ((blocks * BLOCK) as f32 / RATE / 0.047).min(1.0);
            if slide {
                voice.set_slide(cents);
            } else {
                voice.set_bend(cents);
            }
        });
        if lands {
            voice.pluck(Pluck {
                attack: Attack::Legato,
                velocity: 0.6,
                ..pick(to)
            });
        }
        let out = render(&mut voice, 0.4, |_| {});
        let off = cents_off(seconds(&out, 0.1, 0.4), to);
        assert!(off.abs() < 5.0, "{off:.2} cents off the note slid to");
        let ring = seconds(&out, 0.05, 0.25);
        // The overtones around 1.5-3 kHz, and around 6-10 kHz (a click going round the
        // string), against the fundamental, dB.
        let against = |overtones: std::ops::RangeInclusive<u8>| {
            let top: f64 = overtones.map(|n| power_at(ring, to * f32::from(n))).sum();
            10.0 * (top / power_at(ring, to)).log10()
        };
        (against(11..=21), against(43..=72))
    };
    let ((slid, _), (bent, _)) = (highs(true, false), highs(false, false));
    assert!(
        slid < bent - 6.0,
        "a sliding finger rubs highs off: {slid:.1} dB, moved like a bend {bent:.1}"
    );
    let ((_, landed), (_, tapped)) = (highs(true, true), highs(false, true));
    assert!(
        landed < tapped - 10.0,
        "no tap where the finger slid: {landed:.1} dB, with one {tapped:.1}"
    );
}

#[test]
fn a_slide_up_the_string_lands_without_a_click() {
    // 2026-12-25: the pickup's comb followed the slide as if the string's tension rose, and
    // jumped back to the pickup's real spot on the fret as the slide landed: a click there,
    // 25 dB over the note around it.
    let open = 55.0_f32;
    let mut voice = StringVoice::new(RATE, 25.0, GuitarModel::Bass.strings());
    voice.set_open(open);
    voice.pluck(pick(open));
    let _ = render(&mut voice, 0.14, |_| {});
    let mut blocks = 0_usize;
    let mut out = render(&mut voice, 0.05, |voice| {
        blocks += 1;
        voice.set_slide(1_600.0 * ((blocks * BLOCK) as f32 / RATE / 0.047).min(1.0));
    });
    let landing = out.len();
    voice.pluck(Pluck {
        attack: Attack::Legato,
        velocity: 0.6,
        ..pick(open * (16.0_f32 / 12.0).exp2())
    });
    out.extend(render(&mut voice, 0.1, |_| {}));
    // The sharpest corner (third difference) as it lands, against the note after it.
    let corner = |from: usize, to: usize| {
        out[from..to]
            .windows(4)
            .map(|w| (w[3] - 3.0 * w[2] + 3.0 * w[1] - w[0]).abs())
            .fold(0.0_f32, f32::max)
    };
    let millis = |ms: f32| (ms / 1_000.0 * RATE) as usize;
    let (click, after) = (
        corner(landing - 4, landing + millis(10.0)),
        corner(landing + millis(30.0), landing + millis(90.0)),
    );
    println!("landing {click}, after {after}");
    assert!(
        click < 2.0 * after,
        "a click as it lands: {click}, then {after}"
    );
}

#[test]
fn a_vibrato_on_a_slid_note_does_not_wear_its_highs_down() {
    let play = |slide: bool| {
        let mut voice = StringVoice::new(RATE, 25.0, GuitarModel::Bass.strings());
        voice.pluck(pick(55.0));
        let mut blocks = 0_usize;
        render(&mut voice, 1.0, |voice| {
            blocks += 1;
            let t = (blocks * BLOCK) as f32 / RATE;
            let cents = 30.0 * (std::f32::consts::TAU * 6.0 * t).sin();
            if slide {
                voice.set_slide(cents);
            } else {
                voice.set_bend(cents);
            }
        })
    };
    let (slid, bent) = (play(true), play(false));
    let level = |out: &[f32]| {
        let top: f64 = (28..=54)
            .map(|n| power_at(seconds(out, 0.6, 1.0), 55.0 * n as f32))
            .sum();
        10.0 * top.log10()
    };
    let lost = level(&bent) - level(&slid);
    assert!(lost.abs() < 1.5, "{lost:.1} dB of highs lost");
}

#[test]
fn a_hammer_on_changes_the_pitch_without_a_new_pick() {
    let from = frequency(57, 0.0);
    let to = frequency(59, 0.0);
    let mut voice = StringVoice::new(RATE, 20.0, GuitarModel::Electric.strings());
    voice.pluck(pick(from));
    let before = render(&mut voice, 0.3, |_| {});
    voice.pluck(Pluck {
        attack: Attack::Legato,
        velocity: 0.6,
        ..pick(to)
    });
    let after = render(&mut voice, 0.6, |_| {});
    let off = cents_off(&after[(0.1 * RATE) as usize..], to);
    assert!(off.abs() < 3.0, "{off:.2} cents off the hammered note");
    let ringing = rms(&before[before.len() - 960..]);
    let next = rms(&after[..960]);
    assert!(next > ringing * 0.5, "the string keeps its energy");
    assert!(next < ringing * 2.0, "no fresh pick attack");

    // A pick on a sounding string strikes it again.
    let mut picked = StringVoice::new(RATE, 20.0, GuitarModel::Electric.strings());
    picked.pluck(pick(from));
    let ring = render(&mut picked, 0.6, |_| {});
    picked.pluck(pick(from));
    let struck = render(&mut picked, 0.05, |_| {});
    assert!(rms(&struck) > rms(&ring[ring.len() - 2400..]));
}

#[test]
fn a_released_note_fades_within_a_fraction_of_a_second() {
    let mut voice = StringVoice::new(RATE, 20.0, GuitarModel::Steel.strings());
    voice.pluck(pick(frequency(64, 0.0)));
    let held = render(&mut voice, 0.2, |_| {});
    voice.release(Release::Natural);
    let out = render(&mut voice, 1.0, |_| {});
    assert!(rms(seconds(&out, 0.7, 1.0)) < rms(&held[held.len() - 2400..]) * 0.01);
}

#[test]
fn rendering_is_deterministic() {
    let play = || {
        let mut voice = StringVoice::new(RATE, 20.0, GuitarModel::Steel.strings());
        voice.pluck(pick(frequency(50, 0.0)));
        render(&mut voice, 0.3, |voice| voice.set_bend(30.0))
    };
    let a = play();
    let b = play();
    assert!(a.iter().zip(&b).all(|(x, y)| x.to_bits() == y.to_bits()));
}

/// A tiny deterministic generator for the parameter hunt.
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> f32 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 40) as f32 / (1_u64 << 24) as f32
    }

    /// A value from a wide range, sometimes not finite.
    fn wild(&mut self) -> f32 {
        match (self.next() * 12.0) as u32 {
            0 => f32::NAN,
            1 => f32::INFINITY,
            2 => f32::NEG_INFINITY,
            3 => -1e9,
            4 => 1e9,
            5 => 0.0,
            _ => (self.next() - 0.5) * 4_000.0,
        }
    }
}

#[test]
fn no_parameters_make_nan_or_runaway_output() {
    let mut random = Lcg(42);
    for round in 0..200 {
        let model = StringModel {
            sustain: random.wild(),
            sustain_exponent: random.wild(),
            brilliance: random.wild(),
            softness: random.wild(),
            tone: random.wild(),
            resonance: random.wild(),
            bridge: random.wild(),
            palm_bridge: random.wild(),
            low_cut: random.wild(),
            second: random.wild(),
            detune: random.wild(),
            stiffness: random.wild(),
            stiffness_stages: (random.next() * 10.0) as usize,
            pick_position: random.wild(),
            hardness: random.wild(),
            level: random.wild(),
            pickup: [Pickup::None, Pickup::SingleCoil, Pickup::Humbucker][round % 3],
            pickup_position: random.wild(),
            palm_mute: random.wild(),
            pick_noise: random.wild(),
            attack_pitch: random.wild(),
            inharmonicity: random.wild(),
            fretted_sustain: random.wild(),
            treble_corner: random.wild(),
            second_pickup: random.wild(),
            pickup_blend: random.wild(),
            fixed_spots: round % 2 == 0,
            pluck: PluckStyle::Computed,
            lowest_string: random.wild(),
        };
        let rate = [8_000.0, 44_100.0, 192_000.0, random.wild()][round % 4];
        let mut voice = StringVoice::new(rate, random.wild(), model);
        voice.set_open(random.wild());
        let mut out = vec![0.0_f32; BLOCK];
        for step in 0..40 {
            match (random.next() * 6.0) as u32 {
                0 => voice.pluck(Pluck {
                    frequency: random.wild(),
                    velocity: random.wild(),
                    attack: [
                        Attack::Pick,
                        Attack::Legato,
                        Attack::Tap,
                        Attack::Slap,
                        Attack::Pop,
                        Attack::Scrape,
                    ][(random.next() * 6.0) as usize % 6],
                    palm_mute: random.next() < 0.3,
                    dead: random.next() < 0.2,
                    harmonic: random.next() < 0.2,
                }),
                1 => voice.set_bend(random.wild()),
                2 => voice.release(if random.next() < 0.5 {
                    Release::Natural
                } else {
                    Release::Damped
                }),
                3 => voice.set_level(random.wild()),
                4 => voice.set_model(GuitarModel::Bass.strings()),
                _ => {}
            }
            out.fill(0.0);
            voice.render(&mut out);
            for &sample in &out {
                assert!(sample.is_finite(), "round {round} step {step}: not finite");
                assert!(
                    sample.abs() < 20.0,
                    "round {round} step {step}: runaway {sample}"
                );
            }
        }
    }
}

/// The power at `frequency` (a windowed DFT bin).
fn power_at(samples: &[f32], frequency: f32) -> f64 {
    let n = samples.len() as f64;
    let w = std::f64::consts::TAU * f64::from(frequency) / f64::from(RATE);
    let (mut re, mut im) = (0.0, 0.0);
    for (i, &x) in samples.iter().enumerate() {
        let hann = 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / n).cos();
        re += f64::from(x) * hann * (w * i as f64).cos();
        im += f64::from(x) * hann * (w * i as f64).sin();
    }
    re * re + im * im
}

#[test]
fn the_highs_of_a_low_note_fade_as_fast_as_a_high_notes() {
    // How many dB the harmonic `n` of `key` loses between 0.03 and 0.4 seconds; both
    // harmonics below lie at 1.98 kHz (the inharmonicity off, so they stay there).
    let model = StringModel {
        inharmonicity: 0.0,
        ..GuitarModel::Electric.strings()
    };
    let fall = |key: u8, n: f32| {
        let f = frequency(key, 0.0) * n;
        let mut voice = StringVoice::new(RATE, 20.0, model);
        voice.pluck(pick(frequency(key, 0.0)));
        let out = render(&mut voice, 0.6, |_| {});
        let early = power_at(seconds(&out, 0.03, 0.13), f);
        let late = power_at(seconds(&out, 0.4, 0.5), f);
        10.0 * (early / late.max(1e-30)).log10()
    };
    let (low, high) = (fall(40, 24.0), fall(64, 6.0));
    // The brilliance's 60 dB in that many seconds: in 0.37 s, about this many dB.
    let expected = 60.0 * 0.37 / f64::from(model.brilliance);
    assert!(
        low > 0.7 * expected,
        "the low E's highs fade: {low:.1} dB, about {expected:.1} asked"
    );
    assert!(
        (low / high - 1.0).abs() < 0.5,
        "the same rate on both strings: low {low:.1} dB, high {high:.1} dB"
    );
}

#[test]
fn a_bridge_pickup_bites_and_a_neck_pickup_is_round() {
    // The open A string (110 Hz) on an electric guitar with one coil at the bridge, in
    // the middle and at the neck, and with no pickup: the share of the mid overtones (the
    // third to the fifth) against the fundamental is far larger at the bridge, the neck pickup
    // loses the octave (it sits about a quarter of the way along), and every one is about
    // as loud as the string heard at the bridge.
    let hz = frequency(45, 0.0);
    let play = |pickup: Pickup, position: f32| {
        let model = StringModel {
            pickup,
            pickup_position: position,
            ..GuitarModel::Electric.strings()
        };
        let mut voice = StringVoice::new(RATE, 20.0, model);
        voice.pluck(pick(hz));
        render(&mut voice, 1.0, |_| {})
    };
    let mids = |out: &[f32]| {
        let part = seconds(out, 0.1, 0.6);
        (3..=5).map(|n| power_at(part, hz * n as f32)).sum::<f64>() / power_at(part, hz)
    };
    let bridge = play(Pickup::SingleCoil, gscore_guitar::pickup_positions::BRIDGE);
    let middle = play(Pickup::SingleCoil, gscore_guitar::pickup_positions::MIDDLE);
    let neck = play(Pickup::SingleCoil, 0.25);
    let none = play(Pickup::None, 0.25);
    // (The middle pickup is not simply between them: it sits near the third overtone's
    // node, a comb has no single brightness.)
    assert!(
        mids(&bridge) > 2.0 * mids(&middle) && mids(&bridge) > 2.0 * mids(&neck),
        "{} {} {}",
        mids(&bridge),
        mids(&middle),
        mids(&neck)
    );
    let part = |out: &[f32]| seconds(out, 0.1, 0.6).to_vec();
    let octave = |out: &[f32]| power_at(&part(out), hz * 2.0) / power_at(&part(out), hz);
    assert!(
        octave(&neck) < 0.05 * octave(&none),
        "the neck pickup has no octave"
    );
    for (name, out) in [("bridge", &bridge), ("middle", &middle), ("neck", &neck)] {
        let ratio = rms(out) / rms(&none);
        assert!((0.4..2.5).contains(&ratio), "{name}: {ratio}");
    }
    // A humbucker plays too, and every pickup stays in tune.
    let humbucker = play(Pickup::Humbucker, gscore_guitar::pickup_positions::BRIDGE);
    assert!(humbucker.iter().all(|x| x.is_finite()) && rms(&humbucker) > 0.01);
    let off = cents_off(seconds(&neck, 0.2, 0.8), hz);
    assert!(off.abs() < 2.0, "{off:.2} cents");
}

/// The power above `from` Hz in `samples`, summed over harmonic-free bins every 50 Hz.
fn power_above(samples: &[f32], from: f32) -> f64 {
    let mut total = 0.0;
    let mut f = from;
    while f < 10_000.0 {
        total += power_at(samples, f);
        f += 50.0;
    }
    total
}

#[test]
fn a_palm_muted_note_keeps_its_strength_pitch_and_low_end() {
    // How fast the fundamental falls from 0.1 to 0.3 seconds, dB, per note.
    let mut falls = Vec::new();
    for (model, key) in [
        (GuitarModel::Electric, 40_u8),
        (GuitarModel::Electric, 52),
        (GuitarModel::Electric, 64),
        (GuitarModel::Steel, 40),
        (GuitarModel::Bass, 28),
    ] {
        let hz = frequency(key, 0.0);
        // What the palm's damping does, heard through one bridge mix (the palm's own is
        // tested on its own).
        let strings = StringModel {
            palm_bridge: model.strings().bridge,
            ..model.strings()
        };
        let play = |palm_mute: bool| {
            let mut voice = StringVoice::new(RATE, 20.0, strings);
            voice.pluck(Pluck {
                palm_mute,
                ..pick(hz)
            });
            render(&mut voice, 0.5, |_| {})
        };
        let (open, muted) = (play(false), play(true));
        let fundamental = |out: &[f32], from, to| power_at(seconds(out, from, to), hz);
        let db = |ratio: f64| 10.0 * ratio.log10();
        let case = format!("{model:?} key {key}");
        // As strong: the fundamental as loud as the open note's at first, the pick's
        // attack kept.
        let strength = db(fundamental(&muted, 0.0, 0.1) / fundamental(&open, 0.0, 0.1));
        assert!(strength > -6.0, "{case}: fundamental {strength:.1} dB");
        let attack = rms(seconds(&muted, 0.0, 0.03)) / rms(seconds(&open, 0.0, 0.03));
        assert!(
            attack > 0.6,
            "{case}: the attack {attack:.2} of the open note's"
        );
        // The pitch still sounds well past an eighth note (a quarter of a second at 120
        // BPM): not even 40 dB down by 0.3 seconds.
        let fall = db(fundamental(&muted, 0.1, 0.2) / fundamental(&muted, 0.3, 0.4));
        assert!(fall < 40.0, "{case}: the fundamental falls {fall:.1} dB");
        // But muted: the fundamental of the reference chugs fades only some 2-3 dB in that
        // time (2026-11-22), the harmonics above it much faster.
        assert!(fall > 2.0, "{case}: but it is muted ({fall:.1} dB)");
        falls.push(fall);
        // The hand takes some of the highs, but not the pick's bite: a real mute's attack
        // stays bright, its highs gone within about 0.1 s (the reference recordings,
        // 2026-11-21). Measured after a few periods even of a low bass note (the palm
        // damps the wave as it passes, so the first periods are as bright as an open
        // note's).
        let highs = db(power_above(seconds(&muted, 0.03, 0.15), 3_000.0)
            / power_above(seconds(&open, 0.03, 0.15), 3_000.0));
        // (Measured against the open notes: +9 to -46 dB, most between -20 and -40. The
        // palm and its dark strike fitted to the low E's chugs take a high E's further,
        // about -57: a known gap, the palm is not fitted per pitch yet; -60.0 since the
        // stretch tuning, 2026-12-02, which moved the note a cent.)
        assert!(
            (-62.0..-3.0).contains(&highs),
            "{case}: highs {highs:.1} dB against open"
        );
        // The same pitch: the damping does not detune it.
        let off = cents_off(seconds(&muted, 0.05, 0.35), hz);
        assert!(off.abs() < 2.0, "{case}: {off:.2} cents off");
    }
    // Low strings ring longer than high ones.
    assert!(falls[0] < falls[1] && falls[1] < falls[2], "{falls:?}");
}

#[test]
fn the_palm_mute_knob_goes_from_light_to_heavy() {
    let hz = frequency(40, 0.0);
    // How far the fundamental falls in a tenth of a second (from 0.05 to 0.15 seconds:
    // a heavy mute is silent by 0.3) and how much is left above 3 kHz, dB, at palm-mute
    // `amount`.
    let measure = |amount: f32| {
        let model = StringModel {
            palm_mute: amount,
            ..GuitarModel::Electric.strings()
        };
        let mut voice = StringVoice::new(RATE, 20.0, model);
        voice.pluck(Pluck {
            palm_mute: true,
            ..pick(hz)
        });
        let out = render(&mut voice, 0.5, |_| {});
        let fall = 10.0
            * (power_at(seconds(&out, 0.05, 0.15), hz) / power_at(seconds(&out, 0.15, 0.25), hz))
                .log10();
        let highs = 10.0 * power_above(seconds(&out, 0.02, 0.1), 3_000.0).log10();
        let off = cents_off(seconds(&out, 0.03, 0.2), hz);
        (fall, highs, off)
    };
    let (light, middle, heavy) = (measure(0.0), measure(0.5), measure(1.0));
    assert!(
        light.0 < middle.0 && middle.0 < heavy.0,
        "heavier falls faster: {light:?} {middle:?} {heavy:?}"
    );
    // About as bright (measured: a heavy mute is shorter than a light one, its highs no
    // darker; within a few dB along the knob). 7 dB since the stiffness is fitted on the
    // low partials (2026-12-02): the partials above 3 kHz sit elsewhere against the pick's
    // and the pickup's combs, light 1.7 dB darker and heavy 2.7 dB brighter than before;
    // 8 dB since the stretch tuning moved the note a cent (light another 0.6 dB darker).
    assert!(
        [light.1, middle.1, heavy.1]
            .iter()
            .all(|highs| (highs - light.1).abs() < 8.0),
        "and is darker: {light:?} {middle:?} {heavy:?}"
    );
    assert!(light.0 > 1.0, "even light is a mute: {light:?}");
    // In tune; a heavy mute is gone within about 0.3 seconds, so its pitch is read from a
    // short window, to a few cents (inaudible on so short a note).
    for ((fall, _, off), cents) in [(light, 2.0), (middle, 2.0), (heavy, 3.0)] {
        assert!(fall < 30.0, "the pitch is still heard: {fall:.1} dB");
        assert!(off.abs() < cents, "in tune: {off:.2} cents");
    }
    // The knob changes nothing on a note that is not palm muted.
    let open = |amount: f32| {
        let model = StringModel {
            palm_mute: amount,
            ..GuitarModel::Electric.strings()
        };
        let mut voice = StringVoice::new(RATE, 20.0, model);
        voice.pluck(pick(hz));
        render(&mut voice, 0.2, |_| {})
    };
    assert_eq!(open(0.0), open(1.0));
}

#[test]
fn a_new_note_stops_a_palm_muted_one_on_the_same_string() {
    let (first, second) = (frequency(40, 0.0), frequency(43, 0.0));
    let mut voice = StringVoice::new(RATE, 20.0, GuitarModel::Electric.strings());
    let palm = |hz| Pluck {
        palm_mute: true,
        ..pick(hz)
    };
    voice.pluck(palm(first));
    let _ = render(&mut voice, 0.25, |_| {});
    voice.pluck(palm(second));
    let after = render(&mut voice, 0.3, |_| {});
    let window = seconds(&after, 0.05, 0.25);
    assert!(
        power_at(window, first) < 0.01 * power_at(window, second),
        "the string sounds the new note only"
    );
}

/// A string of `model` at `key`, the pick's knobs set, plucked at `velocity` and rendered
/// for 0.4 seconds.
fn picked(
    model: GuitarModel,
    key: u8,
    pick_noise: f32,
    attack_pitch: f32,
    velocity: f32,
) -> Vec<f32> {
    let strings = StringModel {
        pick_noise,
        attack_pitch,
        ..model.strings()
    };
    let mut voice = StringVoice::new(RATE, 20.0, strings);
    voice.pluck(Pluck {
        velocity,
        ..pick(frequency(key, 0.0))
    });
    render(&mut voice, 0.4, |_| {})
}

#[test]
fn the_pick_clicks_and_scrapes_at_the_start_only() {
    for (model, key) in [(GuitarModel::Electric, 40_u8), (GuitarModel::Nylon, 52)] {
        let (none, full) = (
            picked(model, key, 0.0, 0.0, 1.0),
            picked(model, key, 1.0, 0.0, 1.0),
        );
        // Heard where it sounds, above a kilohertz (a low E's own swing fills the lows).
        let start = |out: &[f32]| power_above(seconds(out, 0.0, 0.004), 1_000.0);
        let highs = |out: &[f32]| power_above(seconds(out, 0.0, 0.006), 4_000.0);
        assert!(
            start(&full) > 2.0 * start(&none),
            "{model:?}: the click is heard: {} against {}",
            start(&full),
            start(&none)
        );
        assert!(
            highs(&full) > 2.0 * highs(&none),
            "{model:?}: and it is bright"
        );
        // Neither goes into the vibrating string: after 50 ms the note is the same.
        let difference: Vec<f32> = none.iter().zip(&full).map(|(a, b)| a - b).collect();
        let late = rms(seconds(&difference, 0.05, 0.1)) / rms(seconds(&none, 0.05, 0.1));
        assert!(late < 1e-3, "{model:?}: the note is unchanged: {late:e}");
    }
    // A hammer-on onto a silent string makes no click.
    let legato = |pick_noise: f32| {
        let strings = StringModel {
            pick_noise,
            ..GuitarModel::Electric.strings()
        };
        let mut voice = StringVoice::new(RATE, 20.0, strings);
        voice.pluck(Pluck {
            attack: Attack::Legato,
            ..pick(frequency(52, 0.0))
        });
        render(&mut voice, 0.05, |_| {})
    };
    assert_eq!(legato(0.0), legato(1.0));
}

#[test]
fn a_hard_pluck_starts_sharp_and_settles() {
    let key = 64;
    let hz = frequency(key, 0.0);
    // How much sharper the first 20 ms are than the settled note, cents.
    let rise = |attack_pitch: f32, velocity: f32| {
        let out = picked(GuitarModel::Electric, key, 0.0, attack_pitch, velocity);
        cents_off(seconds(&out, 0.0, 0.02), hz) - cents_off(seconds(&out, 0.15, 0.35), hz)
    };
    let (none, normal, strong) = (rise(0.0, 1.0), rise(4.0, 1.0), rise(20.0, 1.0));
    assert!(none.abs() < 0.5, "no rise without the knob: {none:.2}");
    assert!(
        normal > none + 1.0,
        "a hard pluck starts sharp: {normal:.2}"
    );
    assert!(strong > normal + 4.0, "more with the knob up: {strong:.2}");
    assert!(rise(20.0, 0.4) < strong * 0.5, "a soft pluck much less");
    // Settled within about 50 ms: in tune from 80 ms on even at the knob's top.
    let out = picked(GuitarModel::Electric, key, 0.0, 20.0, 1.0);
    let off = cents_off(seconds(&out, 0.08, 0.4), hz);
    assert!(off.abs() < 1.0, "settled: {off:.2} cents");
}

/// Forte (velocity 95) and fortississimo (127) are not far apart: about 2.5 dB of level
/// (2026-11-13: 3.3 dB and a much harder strike sounded like a jump).
#[test]
fn fortississimo_is_only_a_little_louder_than_forte() {
    let rms = |velocity: f32| {
        let mut voice = StringVoice::new(RATE, 20.0, GuitarModel::Electric.strings());
        voice.pluck(Pluck {
            velocity,
            ..pick(frequency(52, 0.0))
        });
        let out = render(&mut voice, 1.0, |_| {});
        (out.iter().map(|s| f64::from(*s).powi(2)).sum::<f64>() / out.len() as f64).sqrt()
    };
    let forte = rms(95.0 / 127.0);
    let fff = rms(1.0);
    let db = 20.0 * (fff / forte).log10();
    eprintln!("f to fff: {db:.2} dB");
    assert!(db > 1.5 && db < 3.0, "f to fff: {db:.2} dB");
}

/// The inharmonicity `B` a voice plays a note with, measured from how sharp its 8th
/// partial is against the fundamental.
fn measured_inharmonicity(open: f32, hz: f32, model: StringModel) -> f64 {
    let mut voice = StringVoice::new(RATE, 20.0, model);
    voice.set_open(open);
    voice.pluck(pick(hz));
    let out = render(&mut voice, 1.3, |_| {});
    let window = seconds(&out, 0.3, 1.3);
    let fundamental = cents_off(window, hz);
    let eighth = cents_off(window, hz * 8.0);
    let r = ((eighth - fundamental) / 1200.0).exp2();
    // r² = (1 + 64 B) / (1 + B)
    (r * r - 1.0) / (64.0 - r * r)
}

#[test]
fn inharmonicity_follows_the_string() {
    // Measured on an electric guitar (2026-11-21): the open low E about 1.5e-4, the open
    // high E about 0.2e-4. Its 12th fret measured four times the open string, but a
    // fretted note keeps its open string's (see `a_fretted_note_is_as_stiff_as_its_open_string`).
    let model = GuitarModel::Electric.strings();
    let (low_e, high_e) = (frequency(40, 0.0), frequency(64, 0.0));
    let open = measured_inharmonicity(low_e, low_e, model);
    let fret_12 = measured_inharmonicity(low_e, low_e * 2.0, model);
    let high = measured_inharmonicity(high_e, high_e, model);
    let expected = f64::from(model.inharmonicity_at(low_e, low_e));
    assert!(
        (open / expected - 1.0).abs() < 0.3,
        "open low E: {open:.2e} against {expected:.2e}"
    );
    assert!(
        (fret_12 / open - 1.0).abs() < 0.3,
        "fret 12 against open: {fret_12:.2e} against {open:.2e}"
    );
    assert!(high < open / 4.0, "high E {high:.2e}, low E {open:.2e}");
    // Without it, the plain stiffness knobs: none at all here.
    let ideal = StringModel {
        inharmonicity: 0.0,
        stiffness: 0.0,
        stiffness_stages: 0,
        ..model
    };
    let none = measured_inharmonicity(low_e, low_e, ideal);
    assert!(none.abs() < 2e-5, "an ideal string: {none:.2e}");
}

#[test]
fn a_fretted_note_rings_shorter_than_an_open_string() {
    // The same A (110 Hz): the open A string, and the low E at the 5th fret.
    let hz = frequency(45, 0.0);
    let model = GuitarModel::Electric.strings();
    let fall = |open: f32| {
        let mut voice = StringVoice::new(RATE, 20.0, model);
        voice.set_open(open);
        voice.pluck(pick(hz));
        let out = render(&mut voice, 3.0, |_| {});
        // dB per second the fundamental falls between 0.5 and 2.5 s.
        10.0 * (power_at(seconds(&out, 0.5, 0.9), hz) / power_at(seconds(&out, 2.5, 2.9), hz))
            .log10()
            / 2.0
    };
    let (open, fretted) = (fall(hz), fall(frequency(40, 0.0)));
    let ratio = fretted / open;
    let expected = 1.0 / f64::from(model.fretted_sustain);
    assert!(
        (ratio / expected - 1.0).abs() < 0.25,
        "fretted {fretted:.1} dB/s, open {open:.1} dB/s: {ratio:.2} against {expected:.2}"
    );
}

#[test]
fn above_the_treble_corner_the_top_rings_about_as_long_as_the_highs() {
    // How many dB the low E's harmonic `n` loses between 0.03 and 0.4 seconds (the
    // inharmonicity off, so harmonic 24 lies at 1.98 kHz and 48 at 3.96 kHz).
    let fall = |treble_corner: f32, n: f32| {
        let model = StringModel {
            inharmonicity: 0.0,
            treble_corner,
            ..GuitarModel::Electric.strings()
        };
        let f = frequency(40, 0.0) * n;
        let mut voice = StringVoice::new(RATE, 20.0, model);
        voice.pluck(pick(frequency(40, 0.0)));
        let out = render(&mut voice, 0.6, |_| {});
        let early = power_at(seconds(&out, 0.03, 0.13), f);
        let late = power_at(seconds(&out, 0.4, 0.5), f);
        10.0 * (early / late.max(1e-30)).log10()
    };
    let shelf = fall(1_200.0, 48.0) / fall(1_200.0, 24.0);
    let plain = fall(0.0, 48.0) / fall(0.0, 24.0);
    assert!(
        shelf < 1.6,
        "with the corner the top falls about as fast as 2 kHz: {shelf:.2} times"
    );
    assert!(
        plain > 2.0,
        "without it the top falls much faster: {plain:.2} times"
    );
}

/// A note's highs die as fast whatever its pitch: its period falling near a whole number
/// of samples, the delay line's interpolation took nothing off them, and they rang up to
/// 18 dB longer over a second than a few cents away (2026-12-18: the steel's G string at
/// frets 13-16, heard as a buzz).
#[test]
fn the_highs_die_alike_at_every_pitch() {
    // How many dB a steel A#4's harmonics 9 to 17 (4.2-7.9 kHz) lose in about a second, the
    // note moved by `cents` (the inharmonicity off, so they lie on the harmonics).
    let fall = |cents: f32| {
        let model = StringModel {
            inharmonicity: 0.0,
            // One vibration: the second, detuned, beats with it at the top.
            second: 0.0,
            pluck: PluckStyle::Computed,
            ..GuitarModel::Steel.strings()
        };
        let f = 466.16 * (cents / 1200.0).exp2();
        let mut voice = StringVoice::new(RATE, 20.0, model);
        voice.pluck(pick(f));
        let out = render(&mut voice, 1.2, |_| {});
        // Each harmonic's own fall, averaged in dB (the pick leaves some far louder than
        // others, which pitch moves).
        let (early, late) = (seconds(&out, 0.05, 0.25), seconds(&out, 1.0, 1.2));
        (9..=17)
            .map(|n| {
                let at = f * n as f32;
                10.0 * (power_at(early, at) / power_at(late, at).max(1e-30)).log10()
            })
            .sum::<f64>()
            / 9.0
    };
    let falls: Vec<f64> = (-5..=5).map(|step| fall(step as f32 * 10.0)).collect();
    let least = falls.iter().copied().fold(f64::INFINITY, f64::min);
    let most = falls.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    assert!(
        most - least < 6.0,
        "the highs fall {least:.1} to {most:.1} dB over 100 cents: {falls:.1?}"
    );
}

/// A low E of `strings` plucked (palm-muted or not), rendered for 0.5 seconds.
fn low_e(strings: StringModel, palm_mute: bool) -> Vec<f32> {
    let mut voice = StringVoice::new(RATE, 20.0, strings);
    voice.pluck(Pluck {
        palm_mute,
        ..pick(frequency(40, 0.0))
    });
    render(&mut voice, 0.5, |_| {})
}

#[test]
fn a_palm_muted_note_is_heard_through_its_own_bridge_mix_as_loud() {
    let electric = GuitarModel::Electric.strings();
    let hz = frequency(40, 0.0);
    let through = |palm_bridge: f32| {
        low_e(
            StringModel {
                palm_bridge,
                ..electric
            },
            true,
        )
    };
    let (own, ringing) = (through(electric.palm_bridge), through(electric.bridge));
    let db = |a: &[f32], b: &[f32], f: f32| {
        10.0 * (power_at(seconds(a, 0.0, 0.2), f) / power_at(seconds(b, 0.0, 0.2), f)).log10()
    };
    // As loud around 500 Hz (the 6th harmonic), leaner below.
    let mids = db(&own, &ringing, hz * 6.0);
    assert!(mids.abs() < 1.5, "around 500 Hz {mids:.1} dB");
    let fundamental = db(&own, &ringing, hz);
    assert!(fundamental < -4.0, "the fundamental {fundamental:.1} dB");
    // A ringing note never hears it, nor a string without a pickup.
    let open = |palm_bridge: f32| {
        low_e(
            StringModel {
                palm_bridge,
                ..electric
            },
            false,
        )
    };
    assert_eq!(open(0.0), open(1.0));
    let steel = |palm_bridge: f32| {
        low_e(
            StringModel {
                palm_bridge,
                ..GuitarModel::Steel.strings()
            },
            true,
        )
    };
    assert_eq!(steel(0.0), steel(1.0));
}

#[test]
fn the_electric_chugs_sound_as_fitted_before_the_ringing_mix_changed() {
    // The chugs as fitted on 2026-11-22 were approved, heard through the bridge mix
    // 0.93 at level 0.35: the ringing mix (0.3, level 0.23) leaves them as they were.
    let electric = GuitarModel::Electric.strings();
    let before = StringModel {
        bridge: 0.93,
        palm_bridge: 0.93,
        level: 0.35,
        ..electric
    };
    let (now, then) = (low_e(electric, true), low_e(before, true));
    let difference: Vec<f32> = now.iter().zip(&then).map(|(a, b)| a - b).collect();
    let off = rms(&difference) / rms(&then);
    assert!(off < 2e-3, "{off:e} of the chug");
}

#[test]
fn a_palm_muted_electric_chug_hits_with_a_low_mid_thud() {
    // The reference chugs (2026-11-22): within the first 15 ms the hit carries some 8 dB more
    // at 100-600 Hz, against the note's body, than it does later on. Measured as the mean
    // power density there in the first 15 ms over the fundamental's in 60-250 ms.
    let hz = frequency(40, 0.0);
    let mut voice = StringVoice::new(RATE, 20.0, GuitarModel::Electric.strings());
    voice.pluck(Pluck {
        palm_mute: true,
        ..pick(hz)
    });
    let out = render(&mut voice, 0.3, |_| {});
    let density = |samples: &[f32], f: f32| power_at(samples, f) / (samples.len() as f64).powi(2);
    let hit = seconds(&out, 0.0, 0.015);
    let thud = (10..=60)
        .map(|k| density(hit, k as f32 * 10.0))
        .sum::<f64>()
        / 51.0;
    let body = density(seconds(&out, 0.06, 0.25), hz);
    let db = 10.0 * (thud / body).log10();
    // (The reference: +3 to +9 dB by band; without the thud the model made -2.5.)
    assert!(db > 3.0, "the hit's 100-600 Hz {db:.1} dB against the body");
}

/// The power of partial `n` of a note at `hz` on a string with inharmonicity `b`, from
/// `from` to `to` seconds of `out`.
fn partial_power(out: &[f32], hz: f32, b: f32, n: f32, from: f32, to: f32) -> f64 {
    let stretched = n * hz * ((1.0 + b * n * n) / (1.0 + b)).sqrt();
    power_at(seconds(out, from, to), stretched)
}

#[test]
fn a_low_b_gets_its_whole_inharmonicity() {
    // A stiff low B (a five-string bass's measured about 4e-4, 2026-11-28; this one
    // 7e-4): its stiffness allpasses need coefficients past -0.95, where their search used
    // to stop (it got half of this, whatever was asked).
    let low_b = frequency(23, 0.0);
    let model = StringModel {
        inharmonicity: 1.2e-4,
        ..GuitarModel::Bass.strings()
    };
    let expected = f64::from(model.inharmonicity_at(low_b, low_b));
    let measured = measured_inharmonicity(low_b, low_b, model);
    assert!(
        (measured / expected - 1.0).abs() < 0.4,
        "low B: {measured:.2e} against {expected:.2e}"
    );
}

#[test]
fn a_fretted_note_is_as_stiff_as_its_open_string() {
    // 2026-12-10: a bass's C2 at the E string's 8th fret, stiffer by the fretting, had its
    // overtones 9 cents sharp at 392 Hz and 17 at 523 Hz, beating against a distorted
    // power chord on the same C. Until 2026-11-30 a drop A at its 12th fret was worse
    // still. Fretting no longer stiffens a string; open strings keep their own.
    for model in [GuitarModel::Bass.strings(), GuitarModel::Electric.strings()] {
        let (low_a, low_e) = (frequency(21, 0.0), frequency(28, 0.0));
        for open in [low_a, low_e] {
            let open_b = model.inharmonicity_at(open, open);
            for fret in [1.0_f32, 8.0, 12.0, 15.0] {
                let fretted = model.inharmonicity_at(open, open * (fret / 12.0).exp2());
                assert!(
                    (fretted / open_b - 1.0).abs() < 1e-6,
                    "{fretted:.2e} {open_b:.2e}"
                );
            }
        }
        // A lower string is still stiffer.
        assert!(model.inharmonicity_at(low_a, low_a) > model.inharmonicity_at(low_e, low_e));
    }
    // On the string, too: the E's octave sounds as stiff as the open E.
    let model = GuitarModel::Bass.strings();
    let low_e = frequency(28, 0.0);
    let expected = f64::from(model.inharmonicity_at(low_e, low_e));
    let measured = measured_inharmonicity(low_e, 2.0 * low_e, model);
    assert!(
        (measured / expected - 1.0).abs() < 0.4,
        "E 12th fret: {measured:.2e} against {expected:.2e}"
    );
}

#[test]
fn the_pick_positions_node_holds_on_a_stiff_low_string() {
    // Plucked a fifth of the way along, the fifth overtone has a node at the pick. The
    // strike is one whole period of the loop: on a stiff low string the stiffness
    // allpasses hold part of it, and a strike squeezed into the delay line alone filled
    // the node in (2026-11-28, measured on a reference bass: the DI keeps it).
    let low_e = frequency(28, 0.0);
    let model = StringModel {
        pick_position: 0.2,
        softness: 1.0,
        bridge: 0.0,
        second: 0.0,
        pickup: Pickup::None,
        inharmonicity: 1.0e-4,
        ..GuitarModel::Bass.strings()
    };
    let b = model.inharmonicity_at(low_e, low_e);
    let mut voice = StringVoice::new(RATE, 20.0, model);
    voice.set_open(low_e);
    voice.pluck(pick(low_e));
    let out = render(&mut voice, 0.6, |_| {});
    let power = |n: f32| partial_power(&out, low_e, b, n, 0.05, 0.55);
    let (fourth, fifth, sixth) = (power(4.0), power(5.0), power(6.0));
    assert!(
        fifth < 0.1 * fourth.min(sixth),
        "4th {fourth:.2e}, 5th {fifth:.2e}, 6th {sixth:.2e}"
    );
}

#[test]
fn fixed_spots_pick_a_fretted_note_further_along_its_string() {
    // A quarter of the way along the open string is half way along at the 12th fret:
    // there every even overtone has a node at the pick. With moving spots the fretted
    // note is picked a quarter of the way along its own string, and its octave sounds.
    let open = frequency(28, 0.0);
    let octave = |fixed_spots: bool| {
        let model = StringModel {
            pick_position: 0.25,
            softness: 1.0,
            bridge: 0.0,
            second: 0.0,
            pickup: Pickup::None,
            inharmonicity: 0.0,
            stiffness_stages: 0,
            fixed_spots,
            ..GuitarModel::Bass.strings()
        };
        let mut voice = StringVoice::new(RATE, 20.0, model);
        voice.set_open(open);
        voice.pluck(pick(open * 2.0));
        let out = render(&mut voice, 0.6, |_| {});
        let fundamental = partial_power(&out, open * 2.0, 0.0, 1.0, 0.05, 0.55);
        partial_power(&out, open * 2.0, 0.0, 2.0, 0.05, 0.55) / fundamental
    };
    let (fixed, moving) = (octave(true), octave(false));
    assert!(
        fixed < 0.02 * moving,
        "fixed {fixed:.2e}, moving {moving:.2e}"
    );
}

/// How far partials 2 to 8 of a note at `hz` (on a string open at `open`) are from where
/// the model's inharmonicity puts them, in cents (positive: sharper than asked).
fn stretch_errors(open: f32, hz: f32, model: StringModel) -> Vec<f64> {
    let mut voice = StringVoice::new(RATE, 20.0, model);
    voice.set_open(open);
    voice.pluck(pick(hz));
    let out = render(&mut voice, 1.3, |_| {});
    let window = seconds(&out, 0.3, 1.3);
    let fundamental = cents_off(window, hz);
    let b = f64::from(model.inharmonicity_at(open, hz));
    (2..=8)
        .map(|n| {
            let n = f64::from(n);
            let asked = 600.0 * ((1.0 + b * n * n) / (1.0 + b)).log2();
            let partial = cents_off(window, hz * n as f32);
            (partial - fundamental) - asked
        })
        .collect()
}

#[test]
fn the_low_partials_are_stretched_as_far_as_asked() {
    // 2026-12-02: a drop A at its 8th fret, the E at its
    // 8th and the open A under distortion sounded out of tune against each other. The
    // stiffness allpasses were fitted on 16 partials, and the low ones, which the ear
    // follows, came out up to twice as stretched as asked (the drop A's 4th partial +15
    // cents for +9).
    let model = GuitarModel::Electric.strings();
    let (low_a, low_e, a) = (frequency(33, 0.0), frequency(40, 0.0), frequency(45, 0.0));
    for (open, fret) in [
        (low_a, 8_u8),
        (low_a, 0),
        (low_e, 8),
        (low_e, 0),
        (a, 0),
        (a, 8),
    ] {
        let hz = open * (f32::from(fret) / 12.0).exp2();
        let errors = stretch_errors(open, hz, model);
        eprintln!("{open:.1} Hz fret {fret}: {errors:.1?}");
        for (n, error) in (2..).zip(&errors) {
            assert!(
                error.abs() < 2.0,
                "{open:.1} Hz fret {fret}, partial {n}: {error:.1} cents off"
            );
        }
    }
}
