//! A steel-string acoustic's body as a microphone in front of it hears it, measured: the
//! owner's guitar (2026-11-28), its under-saddle pickup and a large-diaphragm microphone
//! recorded together on the same notes, chords and strums (`docs/reference-recordings.md`).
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

/// The body's gain, dB, from [`START`] on.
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

/// The rate the response is made at, its transform's size and its length (seconds).
const RATE: u32 = 48_000;
const SIZE: usize = 1 << 15;
const SECONDS: f32 = 0.4;

/// The body's gain at `frequency` (Hz), dB: between the measured ones, linearly over the
/// octaves; outside them, the nearest.
fn gain_at(frequency: f32) -> f32 {
    let position = (frequency.max(1.0) / START).log2() * PER_OCTAVE;
    let last = GAINS.len().saturating_sub(1);
    if position <= 0.0 {
        return GAINS.first().copied().unwrap_or(0.0);
    }
    // In range: `position` is positive and below the table's length here.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let index = position.floor() as usize;
    if index >= last {
        return GAINS.get(last).copied().unwrap_or(0.0);
    }
    let share = position - position.floor();
    let (a, b) = (
        GAINS.get(index).copied().unwrap_or(0.0),
        GAINS.get(index.saturating_add(1)).copied().unwrap_or(0.0),
    );
    a + (b - a) * share
}

/// The measured body's impulse response (made once, shared).
pub fn measured_body_response() -> Arc<ImpulseResponse> {
    static RESPONSE: LazyLock<Arc<ImpulseResponse>> = LazyLock::new(|| {
        Arc::new(
            ImpulseResponse::from_samples(&minimum_phase(), RATE).unwrap_or_else(|_| {
                // Never: the response is finite and not empty. A plain impulse keeps the
                // block playing should it ever be.
                ImpulseResponse::from_samples(&[1.0], RATE)
                    .unwrap_or_else(|_| unreachable_response())
            }),
        )
    });
    Arc::clone(&RESPONSE)
}

/// Never reached: a one-sample impulse is a valid response.
fn unreachable_response() -> ImpulseResponse {
    ImpulseResponse::from_samples(&[1.0], RATE).unwrap_or_else(|_| unreachable_response())
}

/// The response with the gains' magnitude at minimum phase (the folded cepstrum of the log
/// magnitude), cut to [`SECONDS`] with a fade over its last tenth.
fn minimum_phase() -> Vec<f32> {
    let fft = Fft::new(SIZE);
    let bin = RATE as f32 / SIZE as f32;
    let half = SIZE / 2;
    // The log magnitude, the same on both halves of the spectrum.
    let mut data: Vec<Complex> = (0..SIZE)
        .map(|k| {
            let frequency = k.min(SIZE.saturating_sub(k)) as f32 * bin;
            Complex::new(gain_at(frequency) * std::f32::consts::LN_10 / 20.0, 0.0)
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
    fn the_response_has_the_measured_gains() {
        let response = minimum_phase();
        // Smooth stretches of the table, where one bin reads its gain.
        for frequency in [150.0, 400.0, 1_000.0, 3_000.0, 8_000.0] {
            let wanted = gain_at(frequency);
            let got = response_gain(&response, frequency);
            assert!(
                (got - wanted).abs() < 2.0,
                "{frequency} Hz: {got:.1} dB, measured {wanted:.1}"
            );
        }
        // The air resonance stands well above the boxy mids.
        assert!(response_gain(&response, 100.0) > response_gain(&response, 500.0) + 20.0);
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
    }
}
