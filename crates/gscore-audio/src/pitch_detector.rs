//! Monophonic tuner analysis for a worker, independent of the capture device.
//! YIN's cumulative mean normalized difference finds the first plausible period.
//! Search coarse lags first, then refine at the original rate without resampling.

/// One equal-tempered pitch estimate.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Reading {
    /// Measured fundamental in Hz.
    pub frequency: f32,
    /// Nearest MIDI note number (A4 is 69).
    pub note: u8,
    /// Signed offset from that note. Positive means sharp.
    pub cents: f32,
}

/// Number of mono samples needed for one reading, about 85–93 ms.
pub fn window_size(rate: u32) -> Option<usize> {
    match rate {
        44_100 | 48_000 => Some(4096),
        88_200 | 96_000 => Some(8192),
        _ => None,
    }
}

/// Estimate a single note from exactly one normalized mono window, without
/// allocating. Returns `None` for invalid input, weak or unclear signals, or
/// pitches outside 30–1400 Hz. Reference A4 is in Hz.
pub fn detect(samples: &[f32], rate: u32, reference_a: f32) -> Option<Reading> {
    track(samples, rate, reference_a, None)
}

/// Follow a fading note below the level required to acquire a new pitch.
pub(crate) fn track(
    samples: &[f32],
    rate: u32,
    reference_a: f32,
    previous: Option<Reading>,
) -> Option<Reading> {
    let size = window_size(rate)?;
    if samples.len() != size || !(415.0..=466.0).contains(&reference_a) {
        return None;
    }
    let mut sum = 0.0_f64;
    let mut energy = 0.0_f64;
    for &sample in samples {
        if !(-1.0..=1.0).contains(&sample) {
            return None;
        }
        let x = f64::from(sample);
        sum += x;
        energy += x * x;
    }
    // Remove DC from the level estimate. Differencing already cancels it.
    let mean = sum / size as f64;
    let power = energy / size as f64 - mean * mean;
    // Acquire at -60 dBFS RMS. Only the same pitch may decay to -80 dBFS.
    let quiet = power < 1e-6;
    if power < 1e-8 || (quiet && previous.is_none()) {
        return None;
    }
    let rate = f64::from(rate);
    let period = period(samples, rate)?;
    // Allow a sub-cent interpolation error at either endpoint (0.01% ≈ 0.17 cents).
    let frequency = rate / period;
    if quiet && (1200.0 * (frequency / f64::from(previous?.frequency)).log2()).abs() > 50.0 {
        return None;
    }
    if !(30.0 * 0.9999..=1400.0 * 1.0001).contains(&frequency)
        || fundamental_power(samples, period, mean) < 0.02 * power
    {
        return None;
    }
    let frequency = frequency.clamp(30.0, 1400.0);
    let pitch = 69.0 + 12.0 * (frequency / f64::from(reference_a)).log2();
    let note = pitch.round();
    Some(Reading {
        frequency: frequency as f32,
        // The frequency and reference bounds above imply MIDI 21..=91.
        note: note as u8,
        cents: ((pitch - note) * 100.0) as f32,
    })
}

// Two notes can repeat together at a frequency neither string plays. Require
// at least 2% of the signal power at the proposed fundamental. Project onto a
// sine and cosine over whole periods to suppress leakage from the overtones.
fn fundamental_power(samples: &[f32], period: f64, mean: f64) -> f64 {
    let count = ((samples.len() as f64 / period).floor() * period).round() as usize;
    if count == 0 {
        return 0.0;
    }
    let (sin, cos) = (std::f64::consts::TAU / period).sin_cos();
    let (mut x, mut y) = (1.0, 0.0);
    let (mut real, mut imag) = (0.0, 0.0);
    for &sample in samples.iter().take(count) {
        let value = f64::from(sample) - mean;
        real += value * x;
        imag += value * y;
        (x, y) = (x * cos - y * sin, y * cos + x * sin);
    }
    2.0 * (real * real + imag * imag) / (count as f64).powi(2)
}

fn period(samples: &[f32], rate: f64) -> Option<f64> {
    let reference = samples.get(..samples.len() / 2)?;
    let difference = |lag: usize| {
        let shifted = samples.get(lag..)?.get(..reference.len())?;
        Some(
            reference
                .iter()
                .zip(shifted)
                .map(|(a, b)| {
                    let d = a - b;
                    d * d
                })
                .sum::<f32>(),
        )
    };
    // At most 400 coarse lags plus two neighbours. Keep every sample in the
    // comparison so high harmonics don't alias into a different note.
    let step = samples.len() / 1024;
    let limit = (rate / (30.0 * step as f64)).ceil() as usize + 2;
    let mut total = 0.0;
    let mut previous = 1.0;
    for i in 1..=limit {
        let lag = i * step;
        let diff = difference(lag)?;
        total += diff;
        if total == 0.0 {
            continue;
        }
        let normalized = diff * i as f32 / total;
        if previous < 0.12 && normalized >= previous {
            // Locate the actual valley within one coarse step either side.
            let start = lag.saturating_sub(2 * step).max(1);
            let mut best = start;
            let mut minimum = difference(start)?;
            for candidate in start + 1..=lag {
                let value = difference(candidate)?;
                if value < minimum {
                    best = candidate;
                    minimum = value;
                }
            }
            let left = difference(best - 1)?;
            let right = difference(best + 1)?;
            let curvature = left + right - 2.0 * minimum;
            if curvature <= 0.0 || minimum > left || minimum > right {
                return None;
            }
            let offset = 0.5 * (left - right) / curvature;
            return Some(best as f64 + f64::from(offset));
        }
        previous = normalized;
    }
    None
}

#[cfg(test)]
#[path = "pitch_detector_tests.rs"]
mod tests;
