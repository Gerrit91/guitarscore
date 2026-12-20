//! Deterministic tuner fixtures. No input device, sound bank or browser required.

use super::*;
use std::f64::consts::TAU;

fn signal(rate: u32, wave: impl Fn(f64) -> f64) -> Vec<f32> {
    (0..window_size(rate).unwrap())
        .map(|i| wave(i as f64 / f64::from(rate)) as f32)
        .collect()
}

fn check(input: &[f32], rate: u32, reference: f32, note: u8, cents: f32) {
    let reading = detect(input, rate, reference)
        .unwrap_or_else(|| panic!("no reading for {note} at {rate} Hz"));
    assert_eq!(reading.note, note, "{rate} Hz: {reading:?}");
    assert!(
        (reading.cents - cents).abs() < 3.0,
        "{rate} Hz: {reading:?}"
    );
    assert!(reading.frequency.is_finite());
}

#[test]
fn bass_guitar_and_upper_frets_at_every_rate() {
    for rate in crate::SAMPLE_RATES {
        for (hz, note) in [
            (30.8677, 23),
            (41.2034, 28),
            (73.4162, 38),
            (82.4069, 40),
            (110.0, 45),
            (146.8324, 50),
            (195.9977, 55),
            (246.9417, 59),
            (329.6276, 64),
            (440.0, 69),
            (1318.5102, 88),
        ] {
            let samples = signal(rate, |t| 0.6 * (TAU * hz * t + 0.7).sin());
            check(&samples, rate, 440.0, note, 0.0);
        }
    }
}

#[test]
fn both_ends_of_the_detection_range_are_usable() {
    for rate in crate::SAMPLE_RATES {
        for hz in [30.0, 1400.0] {
            let samples = signal(rate, |t| (TAU * hz * t).sin());
            let reading = detect(&samples, rate, 440.0)
                .unwrap_or_else(|| panic!("no reading for {hz} Hz at {rate}"));
            assert!((f64::from(reading.frequency) / hz - 1.0).abs() < 0.001);
        }
    }
}

#[test]
fn chromatic_sweep_keeps_the_octave_and_signed_offset() {
    for rate in crate::SAMPLE_RATES {
        for note in 23..=89 {
            let hz = 440.0 * 2.0_f64.powf((f64::from(note) - 69.25) / 12.0);
            let input = signal(rate, |t| (TAU * hz * t).sin());
            check(&input, rate, 440.0, note, -25.0);
        }
    }
}

#[test]
fn simulated_stereo_interface_feeds_a_low_b_at_the_highest_rate() {
    let rate = 96_000;
    let samples = signal(rate, |t| (TAU * 30.8677 * t).sin());
    let (mut writer, mut reader) = crate::capture::prepare(2, 2).unwrap();
    for chunk in samples.chunks(137) {
        let stereo: Vec<_> = chunk.iter().flat_map(|&right| [0.0, right]).collect();
        assert!(writer.push(&stereo).is_some());
    }
    let window: Vec<_> = (0..samples.len() / crate::BLOCK)
        .flat_map(|_| reader.read())
        .collect();
    assert_eq!(reader.dropped(), 0);
    check(&window, rate, 440.0, 23, 0.0);
}

#[test]
fn sharp_and_flat_plucks_with_a_stronger_second_harmonic() {
    for cents in [-32.0, 17.0] {
        let hz = 442.0 * 2.0_f64.powf(cents / 1200.0) / 4.0;
        let samples = signal(48_000, |t| {
            let x = TAU * hz * t;
            0.07 + (-5.0 * t).exp()
                * (0.25 * x.sin() + 0.45 * (2.0 * x).sin() + 0.1 * (3.0 * x).cos())
        });
        check(&samples, 48_000, 442.0, 45, cents as f32);
    }
}

#[test]
fn silence_dc_noise_and_ambiguous_pairs_are_unvoiced() {
    let mut seed = 42_u32;
    let noise: Vec<_> = (0..4096)
        .map(|_| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            seed as f32 / u32::MAX as f32 - 0.5
        })
        .collect();
    for samples in [
        vec![0.0; 4096],
        vec![0.7; 4096],
        noise,
        signal(48_000, |t| 0.0001 * (TAU * 220.0 * t).sin()),
        signal(48_000, |t| {
            0.4 * ((TAU * 440.0 * t).sin() + (TAU * 660.0 * t).sin())
        }),
        signal(48_000, |t| {
            0.4 * ((TAU * 110.0 * t).sin() + (TAU * 146.83 * t).sin())
        }),
        signal(48_000, |t| 0.5 * (TAU * 25.0 * t).sin()),
        signal(48_000, |t| 0.5 * (TAU * 1600.0 * t).sin()),
    ] {
        assert_eq!(detect(&samples, 48_000, 440.0), None);
    }
}

#[test]
fn hum_and_clipping_do_not_create_spurious_octaves() {
    // A pure hum is indistinguishable from a sustained note at the same frequency.
    for (hz, level) in [(60.0, 0.1), (440.0, 3.0)] {
        let samples = signal(48_000, |t| (level * (TAU * hz * t).sin()).clamp(-1.0, 1.0));
        if let Some(reading) = detect(&samples, 48_000, 440.0) {
            assert!(
                (f64::from(reading.frequency) - hz).abs() < 0.5,
                "{reading:?}"
            );
        }
    }
}

#[test]
fn reject_bad_sizes_samples_rates_and_references() {
    let mut samples = signal(48_000, |t| (TAU * 440.0 * t).sin());
    for rate in [0, 1, u32::MAX, 96_000] {
        assert_eq!(detect(&samples, rate, 440.0), None);
    }
    for invalid in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, f32::MAX, -2.0] {
        assert_eq!(detect(&samples, 48_000, invalid), None);
        samples[4095] = invalid;
        assert_eq!(detect(&samples, 48_000, 440.0), None);
    }
    assert_eq!(detect(&[], 48_000, 440.0), None);
    assert_eq!(detect(&vec![0.0; 100_000], 48_000, 440.0), None);
}
