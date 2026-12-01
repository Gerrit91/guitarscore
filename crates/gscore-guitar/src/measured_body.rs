//! An acoustic guitar's body as a microphone in front of it hears it, measured: the owner's
//! steel-string guitar (2026-11-28) and nylon-string classical guitar (2026-12-01), each
//! its under-saddle pickup and a large-diaphragm microphone recorded together on the same
//! notes, chords and strums (`docs/reference-recordings.md`).
//!
//! The pickup hears the strings at the bridge, what the string model makes; the microphone
//! hears what the body and the air make of them. Their ratio, measured over six recordings
//! (single notes, chords, techniques, coupling, the fingers and the pick, strumming), is
//! the body: kept here as figures, the gain at every 24th of an octave from 40 Hz (finer
//! where the body's resonances are narrow, smoothed over a 12th of an octave above 500 Hz
//! and a 6th above 2 kHz). Below 62 Hz, where the strings put nothing in, it falls by an
//! octave's 12 dB. (A Cab block plays it, like every response, at unit energy.)
//!
//! The response is made from the gains once, at minimum phase (its energy as early as the
//! gains allow: the air resonance near 100 Hz rings on, the rest is short).
//!
//! Through it, the pickup's recordings came within about 3 dB of the microphone's from 100
//! Hz to 2.5 kHz in every third of an octave; above 4 kHz the microphone also hears the
//! pick and the strum through the air, which the pickup does not.

use std::sync::{Arc, LazyLock};

use crate::fft::{Complex, Fft};
use crate::impulse::ImpulseResponse;

/// The first gain's frequency, Hz, and how many gains an octave has.
const START: f32 = 40.0;
const PER_OCTAVE: f32 = 24.0;

/// The steel-string body's gain, dB, from [`START`] on.
#[rustfmt::skip]
const GAINS: [f32; 216] = [
    -17.0, -16.5, -16.0, -15.5, -15.0, -14.5, -14.0, -13.5, -13.0, -12.5, -12.0, -11.5,
    -11.0, -10.5, -10.0, -9.5, -9.5, -9.5, -7.4, -5.6, -5.6, -3.5, -1.1, 1.6,
    1.6, 1.4, 2.8, 6.0, 6.1, 12.9, 12.9, 15.2, 14.9, 14.6, 8.4, 8.4,
    8.3, 5.2, 3.3, 3.2, 2.9, 2.6, 2.7, 2.5, 2.9, 2.9, 2.4, 2.5,
    3.6, 3.8, 3.0, 2.1, 1.7, 0.4, -1.5, -1.7, -2.5, -8.5, -5.5, -4.7,
    -4.2, -4.8, -8.4, -10.9, -15.3, -15.3, -15.8, -11.2, -12.4, -13.9, -19.5, -29.7,
    -9.6, -8.1, -13.0, -19.6, -15.9, -14.6, -16.6, -16.9, -15.2, -12.0, -10.4, -12.6,
    -16.2, -17.4, -19.9, -23.7, -22.0, -15.8, -15.9, -19.0, -26.3, -27.6, -26.7, -18.8,
    -18.1, -16.6, -15.2, -9.4, -5.6, -3.6, -11.9, -14.1, -15.0, -19.8, -18.5, -17.3,
    -17.1, -25.7, -19.4, -17.8, -17.5, -15.9, -15.6, -22.0, -15.0, -12.7, -11.2, -11.2,
    -15.8, -16.9, -21.2, -17.8, -14.8, -13.4, -14.6, -16.3, -17.1, -18.8, -16.3, -14.7,
    -14.1, -16.1, -19.1, -19.1, -18.4, -17.6, -17.0, -18.3, -21.3, -20.0, -13.6, -12.7,
    -10.9, -12.1, -14.8, -18.7, -19.5, -22.3, -23.2, -19.4, -14.3, -13.7, -11.0, -10.8,
    -10.4, -10.6, -11.3, -10.0, -12.0, -12.8, -12.3, -12.7, -15.9, -16.6, -16.0, -16.1,
    -11.0, -9.5, -12.2, -14.1, -13.8, -12.5, -13.5, -12.8, -14.0, -20.4, -20.9, -19.8,
    -19.4, -16.8, -17.7, -19.8, -20.5, -21.0, -21.5, -22.5, -20.1, -19.8, -19.7, -21.3,
    -25.3, -23.5, -24.3, -23.6, -23.3, -26.8, -27.2, -29.2, -30.9, -30.5, -30.4, -31.3,
    -30.7, -31.9, -29.4, -28.5, -28.6, -29.6, -32.8, -33.7, -34.7, -34.9, -38.4, -39.3,
];

/// The nylon-string classical guitar's body, measured the same way over seven recordings
/// (01-07, played with the fingers): the air resonance near 95 Hz about 12 dB over the
/// mids, the boxy 200 Hz to 2 kHz 15-25 dB under it. Through it the pickup's recordings
/// came within about 3 dB of the microphone's from 80 Hz to 8 kHz in every third octave.
#[rustfmt::skip]
const NYLON_GAINS: [f32; 216] = [
    -6.6, -6.1, -5.6, -5.1, -4.6, -4.1, -3.6, -3.1, -2.6, -2.1, -1.6, -1.1,
    -0.6, -0.1, 0.4, 0.9, 1.4, 1.8, 3.0, 3.9, 4.4, 5.3, 6.1, 6.1,
    6.2, 6.3, 7.3, 8.4, 9.2, 10.9, 10.9, 11.0, 11.1, 12.1, 12.5, 12.3,
    9.6, 3.5, 1.3, -1.3, -2.9, -3.7, -5.1, -5.8, -6.2, -6.4, -6.7, -6.5,
    -6.3, -6.1, -6.6, -8.5, -8.8, -12.7, -13.0, -13.5, -13.8, -18.1, -20.9, -21.8,
    -21.0, -20.2, -14.7, -13.6, -13.5, -18.1, -19.8, -20.0, -20.3, -19.1, -20.6, -25.1,
    -17.7, -15.4, -17.0, -16.6, -17.9, -15.8, -21.3, -19.5, -16.7, -11.1, -11.8, -12.6,
    -16.7, -17.2, -19.4, -17.8, -20.0, -22.1, -20.8, -20.0, -21.0, -23.0, -24.3, -20.5,
    -18.2, -18.9, -22.6, -27.8, -31.0, -31.4, -26.1, -20.3, -17.9, -19.4, -23.7, -25.9,
    -24.6, -22.9, -23.0, -21.4, -22.5, -25.6, -22.2, -19.4, -17.3, -18.0, -22.4, -25.2,
    -23.7, -25.1, -24.7, -23.6, -24.1, -23.6, -23.0, -22.4, -17.6, -17.4, -20.7, -21.5,
    -21.6, -21.2, -22.2, -21.3, -20.8, -20.4, -18.3, -17.1, -17.4, -17.7, -19.3, -20.8,
    -19.4, -18.2, -15.1, -14.6, -13.2, -12.6, -11.9, -9.9, -9.2, -9.3, -9.8, -11.6,
    -12.7, -11.8, -11.6, -11.9, -11.7, -11.5, -11.6, -10.8, -10.5, -11.3, -11.8, -11.6,
    -12.0, -11.8, -11.5, -12.4, -13.7, -13.8, -14.1, -14.2, -14.2, -15.0, -15.8, -16.7,
    -16.9, -17.6, -17.7, -18.0, -18.2, -17.6, -17.9, -18.0, -18.6, -19.6, -19.8, -20.0,
    -20.2, -20.7, -21.0, -20.4, -19.9, -19.4, -18.7, -17.6, -16.8, -16.2, -15.8, -15.2,
    -15.2, -15.3, -15.4, -16.0, -16.5, -16.5, -17.0, -18.1, -18.6, -19.3, -19.3, -19.4,
];

/// The rate the response is made at, its transform's size and its length (seconds).
const RATE: u32 = 48_000;
const SIZE: usize = 1 << 15;
const SECONDS: f32 = 0.4;

/// The body's gain at `frequency` (Hz), dB: between the measured ones, linearly over the
/// octaves; outside them, the nearest.
fn gain_at(gains: &[f32; 216], frequency: f32) -> f32 {
    let position = (frequency.max(1.0) / START).log2() * PER_OCTAVE;
    let last = gains.len().saturating_sub(1);
    if position <= 0.0 {
        return gains.first().copied().unwrap_or(0.0);
    }
    // In range: `position` is positive and below the table's length here.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let index = position.floor() as usize;
    if index >= last {
        return gains.get(last).copied().unwrap_or(0.0);
    }
    let share = position - position.floor();
    let (a, b) = (
        gains.get(index).copied().unwrap_or(0.0),
        gains.get(index.saturating_add(1)).copied().unwrap_or(0.0),
    );
    a + (b - a) * share
}

/// The measured steel-string body's impulse response (made once, shared).
pub fn measured_body_response() -> Arc<ImpulseResponse> {
    static RESPONSE: LazyLock<Arc<ImpulseResponse>> = LazyLock::new(|| response(&GAINS));
    Arc::clone(&RESPONSE)
}

/// The measured nylon-string classical guitar's body's impulse response (made once,
/// shared).
pub fn measured_nylon_body_response() -> Arc<ImpulseResponse> {
    static RESPONSE: LazyLock<Arc<ImpulseResponse>> = LazyLock::new(|| response(&NYLON_GAINS));
    Arc::clone(&RESPONSE)
}

fn response(gains: &[f32; 216]) -> Arc<ImpulseResponse> {
    Arc::new(
        ImpulseResponse::from_samples(&minimum_phase(gains), RATE).unwrap_or_else(|_| {
            // Never: the response is finite and not empty. A plain impulse keeps the block
            // playing should it ever be.
            ImpulseResponse::from_samples(&[1.0], RATE).unwrap_or_else(|_| unreachable_response())
        }),
    )
}

/// Never reached: a one-sample impulse is a valid response.
fn unreachable_response() -> ImpulseResponse {
    ImpulseResponse::from_samples(&[1.0], RATE).unwrap_or_else(|_| unreachable_response())
}

/// The response with the gains' magnitude at minimum phase (the folded cepstrum of the log
/// magnitude), cut to [`SECONDS`] with a fade over its last tenth.
fn minimum_phase(gains: &[f32; 216]) -> Vec<f32> {
    let fft = Fft::new(SIZE);
    let bin = RATE as f32 / SIZE as f32;
    let half = SIZE / 2;
    // The log magnitude, the same on both halves of the spectrum.
    let mut data: Vec<Complex> = (0..SIZE)
        .map(|k| {
            let frequency = k.min(SIZE.saturating_sub(k)) as f32 * bin;
            Complex::new(
                gain_at(gains, frequency) * std::f32::consts::LN_10 / 20.0,
                0.0,
            )
        })
        .collect();
    fft.inverse(&mut data);
    // Folded: the causal part doubled, the rest dropped.
    for (k, value) in data.iter_mut().enumerate() {
        let weight = if k == 0 || k == half {
            1.0
        } else if k < half {
            2.0
        } else {
            0.0
        };
        *value = Complex::new(value.re * weight, 0.0);
    }
    fft.forward(&mut data);
    for value in &mut data {
        let size = value.re.exp();
        *value = Complex::new(size * value.im.cos(), size * value.im.sin());
    }
    fft.inverse(&mut data);
    // In range: a fraction of the transform's size.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let length = ((SECONDS * RATE as f32) as usize).min(SIZE);
    let fade = (length / 10).max(1);
    data.iter()
        .take(length)
        .enumerate()
        .map(|(index, value)| {
            let left = length.saturating_sub(index) as f32 / fade as f32;
            value.re * left.min(1.0)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::indexing_slicing, clippy::arithmetic_side_effects)]

    use super::*;

    /// The response's gain at `frequency`, dB (a single bin of a long transform).
    fn response_gain(response: &[f32], frequency: f32) -> f32 {
        let (mut re, mut im) = (0.0_f64, 0.0_f64);
        for (n, x) in response.iter().enumerate() {
            let angle = -std::f64::consts::TAU * f64::from(frequency) * n as f64 / f64::from(RATE);
            re += f64::from(*x) * angle.cos();
            im += f64::from(*x) * angle.sin();
        }
        (10.0 * (re * re + im * im).log10()) as f32
    }

    #[test]
    fn the_responses_have_the_measured_gains() {
        for (gains, air) in [(&GAINS, 20.0), (&NYLON_GAINS, 20.0)] {
            let response = minimum_phase(gains);
            // Smooth stretches of the table, where one bin reads its gain.
            for frequency in [150.0, 400.0, 1_000.0, 3_000.0, 8_000.0] {
                let wanted = gain_at(gains, frequency);
                let got = response_gain(&response, frequency);
                assert!(
                    (got - wanted).abs() < 2.0,
                    "{frequency} Hz: {got:.1} dB, measured {wanted:.1}"
                );
            }
            // The air resonance stands well above the boxy mids.
            assert!(response_gain(&response, 100.0) > response_gain(&response, 500.0) + air);
        }
    }

    #[test]
    fn its_energy_comes_early_and_dies_away() {
        let response = measured_body_response();
        let samples = response.channel(0).unwrap_or_default();
        let energy =
            |from: usize, to: usize| -> f32 { samples[from..to].iter().map(|x| x * x).sum() };
        let total = energy(0, samples.len());
        assert!(total.is_finite() && total > 0.0);
        // Most of it in the first 20 ms (minimum phase), little after 200 ms.
        assert!(energy(0, 960) > 0.7 * total, "{}", energy(0, 960) / total);
        assert!(energy(9_600, samples.len()) < 0.01 * total);
        assert!(Arc::ptr_eq(&response, &measured_body_response()));
        let nylon = measured_nylon_body_response();
        assert!(Arc::ptr_eq(&nylon, &measured_nylon_body_response()));
        assert!(*nylon != *response, "a body of its own");
    }
}
