//! A live spectrum of one track's sound, for the Sound chain window.
//!
//! The mixer feeds the signal of the one track the interface asked for through
//! [`SpectrumAnalyzer`]: a windowed FFT every [`HOP`] samples, its magnitudes gathered into
//! [`SPECTRUM_BANDS`] bands that are evenly spaced by octave. The bands are published as
//! atomics by [`crate::Meters`], like the levels, so the audio thread never waits for the
//! interface and the interface never waits for the audio thread.
//!
//! Only one chain is analysed at a time (a track's, or one part of a kit's): this is a
//! picture of the sound being shaped, not a measurement of the whole mix, and it must cost
//! the audio callback almost nothing while no Sound chain window shows it.

use std::f32::consts::TAU;

/// How many bands the graph shows, low to high (evenly spaced by octave).
pub const SPECTRUM_BANDS: usize = 64;
/// The quietest level a band shows, in dBFS.
pub const SPECTRUM_FLOOR_DB: f32 = -100.0;
/// The loudest level a band shows, in dBFS (the peak of a full-scale sine).
pub const SPECTRUM_TOP_DB: f32 = 0.0;
/// The analyser's window in samples (a power of two): about 43 ms at 48 kHz.
const WINDOW: usize = 2_048;
/// Samples between two transforms: about 21 ms at 48 kHz, so the graph moves at ~47 a
/// second without transforming the same sound over and over.
const HOP: usize = 1_024;
/// How fast a band falls once its sound stops, in dB per transform.
const DECAY_DB: f32 = 1.2;
/// The lowest frequency the bands cover, in Hz.
const LOW_HZ: f32 = 20.0;
/// The highest frequency the bands cover, in Hz (the Nyquist frequency if it is lower).
const HIGH_HZ: f32 = 20_000.0;

/// One complex number, as the transform uses it.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Complex {
    re: f32,
    im: f32,
}

impl Complex {
    fn new(re: f32, im: f32) -> Self {
        Complex { re, im }
    }

    fn mul(self, other: Complex) -> Complex {
        Complex {
            re: self.re * other.re - self.im * other.im,
            im: self.re * other.im + self.im * other.re,
        }
    }

    fn add(self, other: Complex) -> Complex {
        Complex::new(self.re + other.re, self.im + other.im)
    }

    fn sub(self, other: Complex) -> Complex {
        Complex::new(self.re - other.re, self.im - other.im)
    }
}

/// The windowed FFT and its band mapping. Built once, off the audio thread; [`Self::push`]
/// neither allocates nor fails.
#[derive(Debug)]
pub(crate) struct SpectrumAnalyzer {
    /// The Hann window, one coefficient per sample of the transform.
    window: Vec<f32>,
    /// `2 / sum(window)`: the magnitude of a bin as a sine's amplitude.
    normalize: f32,
    /// The newest [`WINDOW`] mono samples, a ring.
    samples: Vec<f32>,
    /// Where the next sample goes in the ring.
    at: usize,
    /// How many of the ring's slots hold sound (up to [`WINDOW`]).
    filled: usize,
    /// Samples since the last transform.
    since: usize,
    /// `e^(-i 2 pi k / WINDOW)` for `k` below `WINDOW / 2`.
    twiddles: Vec<Complex>,
    /// The transform's working values.
    work: Vec<Complex>,
    /// The first and one-past-last bin of each band.
    starts: [usize; SPECTRUM_BANDS],
    ends: [usize; SPECTRUM_BANDS],
    /// The levels the graph shows, dBFS, low to high (smoothed).
    shown: [f32; SPECTRUM_BANDS],
    /// The track the interface wants, if any; a change clears the old picture.
    target: Option<usize>,
}

impl SpectrumAnalyzer {
    /// An analyser for `sample_rate`, its tables made now. Allocates.
    pub(crate) fn new(sample_rate: u32) -> Self {
        let rate = (sample_rate as f32).max(1.0);
        let top_hz = HIGH_HZ.min(rate * 0.5).max(LOW_HZ * 2.0);
        let window: Vec<f32> = (0..WINDOW)
            .map(|index| {
                let share = index as f32 / (WINDOW.saturating_sub(1)).max(1) as f32;
                0.5 - 0.5 * (TAU * share).cos()
            })
            .collect();
        let sum: f32 = window.iter().sum();
        let twiddles = (0..WINDOW / 2)
            .map(|k| {
                let angle = -TAU * k as f32 / WINDOW as f32;
                Complex::new(angle.cos(), angle.sin())
            })
            .collect();
        let half = WINDOW / 2;
        let mut starts = [1_usize; SPECTRUM_BANDS];
        let mut ends = [2_usize; SPECTRUM_BANDS];
        for band in 0..SPECTRUM_BANDS {
            let share = band as f32 / SPECTRUM_BANDS as f32;
            let next = (band.saturating_add(1)) as f32 / SPECTRUM_BANDS as f32;
            let low = LOW_HZ * (top_hz / LOW_HZ).powf(share);
            let upper = LOW_HZ * (top_hz / LOW_HZ).powf(next);
            let first =
                ((low * WINDOW as f32 / rate).round() as usize).clamp(1, half.saturating_sub(1));
            let last = ((upper * WINDOW as f32 / rate).ceil() as usize)
                .clamp(first.saturating_add(1), half);
            if let (Some(start), Some(end)) = (starts.get_mut(band), ends.get_mut(band)) {
                *start = first;
                *end = last;
            }
        }
        let mut analyzer = SpectrumAnalyzer {
            normalize: if sum > 0.0 { 2.0 / sum } else { 0.0 },
            window,
            samples: vec![0.0; WINDOW],
            at: 0,
            filled: 0,
            since: 0,
            twiddles,
            work: vec![Complex::default(); WINDOW],
            starts,
            ends,
            shown: [SPECTRUM_FLOOR_DB; SPECTRUM_BANDS],
            target: None,
        };
        analyzer.reset();
        analyzer
    }

    /// The track the interface asked for.
    pub(crate) fn target(&self) -> Option<usize> {
        self.target
    }

    /// Follows the interface's choice: a new track clears what the old one showed.
    pub(crate) fn follow(&mut self, target: Option<usize>) {
        if self.target != target {
            self.target = target;
            self.reset();
        }
    }

    /// Silences the graph and forgets the samples in the window.
    pub(crate) fn reset(&mut self) {
        self.samples.fill(0.0);
        self.at = 0;
        self.filled = 0;
        self.since = 0;
        self.shown.fill(SPECTRUM_FLOOR_DB);
    }

    /// Feeds one block of the analysed signal (`left` and `right`; the sum keeping the
    /// spectrum they share). Returns whether a new spectrum is ready in [`Self::bands`].
    pub(crate) fn push(&mut self, left: &[f32], right: &[f32]) -> bool {
        let frames = left.len().min(right.len());
        let mut ready = false;
        for (&left, &right) in left.iter().zip(right).take(frames) {
            let mono = 0.5 * (left + right);
            let mono = if mono.is_finite() { mono } else { 0.0 };
            if let Some(slot) = self.samples.get_mut(self.at) {
                *slot = mono;
            }
            self.at = (self.at.saturating_add(1)) % WINDOW;
            if self.filled < WINDOW {
                self.filled = self.filled.saturating_add(1);
            }
            self.since = self.since.saturating_add(1);
            if self.since >= HOP && self.filled >= WINDOW {
                self.since = 0;
                self.transform();
                ready = true;
            }
        }
        ready
    }

    /// The spectrum's bands, low to high, in dBFS.
    pub(crate) fn bands(&self) -> &[f32; SPECTRUM_BANDS] {
        &self.shown
    }

    /// Transforms the window and moves the shown bands toward its magnitudes.
    fn transform(&mut self) {
        // Oldest first, with the window applied.
        for index in 0..WINDOW {
            let source = (self.at.saturating_add(index)) % WINDOW;
            let sample = self.samples.get(source).copied().unwrap_or(0.0);
            let coefficient = self.window.get(index).copied().unwrap_or(0.0);
            if let Some(value) = self.work.get_mut(index) {
                *value = Complex::new(sample * coefficient, 0.0);
            }
        }
        fft(&mut self.work, &self.twiddles);
        for band in 0..SPECTRUM_BANDS {
            let first = self.starts.get(band).copied().unwrap_or(1);
            let last = self
                .ends
                .get(band)
                .copied()
                .unwrap_or_else(|| first.saturating_add(1))
                .max(first.saturating_add(1));
            let mut power = 0.0_f32;
            for bin in first..last {
                if let Some(value) = self.work.get(bin) {
                    power = power.max(value.re * value.re + value.im * value.im);
                }
            }
            let amplitude = power.sqrt() * self.normalize;
            let level = if amplitude > 0.0 {
                20.0 * amplitude.log10()
            } else {
                SPECTRUM_FLOOR_DB
            };
            let level = level.clamp(SPECTRUM_FLOOR_DB, SPECTRUM_TOP_DB);
            let previous = self.shown.get(band).copied().unwrap_or(SPECTRUM_FLOOR_DB);
            let fallen = (previous - DECAY_DB).max(SPECTRUM_FLOOR_DB);
            if let Some(slot) = self.shown.get_mut(band) {
                *slot = level.max(fallen);
            }
        }
    }
}

/// A forward radix-2 FFT of `values` (a power of two long), in place. The tables are
/// [`SpectrumAnalyzer::new`]'s; this neither allocates nor fails.
fn fft(values: &mut [Complex], twiddles: &[Complex]) {
    let size = values.len();
    if size < 2 || !size.is_power_of_two() {
        return;
    }
    // Bit-reversal permutation.
    let mut reversed = 0_usize;
    for index in 1..size {
        let mut bit = size >> 1;
        while reversed & bit != 0 {
            reversed ^= bit;
            bit >>= 1;
        }
        reversed |= bit;
        if index < reversed {
            values.swap(index, reversed);
        }
    }
    // Butterflies, shortest first.
    let mut length = 2_usize;
    while length <= size {
        let half = length / 2;
        let step = size / length;
        for chunk in values.chunks_mut(length) {
            if chunk.len() < length {
                continue;
            }
            let (left, right) = chunk.split_at_mut(half);
            for ((a, b), twiddle) in left
                .iter_mut()
                .zip(right.iter_mut())
                .zip(twiddles.iter().step_by(step))
            {
                let product = twiddle.mul(*b);
                let even = *a;
                *b = even.sub(product);
                *a = even.add(product);
            }
        }
        length = length.saturating_mul(2);
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::indexing_slicing, clippy::unwrap_used)]

    use super::*;

    const RATE: u32 = 48_000;
    const BLOCK: usize = 64;

    /// The band a frequency lands in, as the analyzer's mapping.
    fn band_of(frequency: f32) -> usize {
        let share = (frequency / LOW_HZ).ln() / (HIGH_HZ / LOW_HZ).ln();
        (share * SPECTRUM_BANDS as f32) as usize
    }

    #[test]
    fn a_sine_lands_in_its_band_and_the_graph_falls_to_the_floor() {
        let mut analyzer = SpectrumAnalyzer::new(RATE);
        analyzer.follow(Some(3));
        let mut left = [0.0_f32; BLOCK];
        let step = TAU * 1_125.0 / RATE as f32;
        let mut phase = 0.0_f32;
        // One second of a half-scale 1.125 kHz sine (a whole FFT bin): about -6 dBFS.
        for _ in 0..(RATE as usize / BLOCK) {
            for sample in &mut left {
                *sample = 0.5 * phase.sin();
                phase += step;
                if phase > TAU {
                    phase -= TAU;
                }
            }
            let _ = analyzer.push(&left, &left);
        }
        let expected = band_of(1_125.0);
        let loudest = analyzer
            .bands()
            .iter()
            .enumerate()
            .max_by(|(_, a), (_, b)| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal))
            .map(|(band, _)| band)
            .unwrap();
        assert!(
            loudest.abs_diff(expected) <= 1,
            "1.125 kHz landed in band {loudest}, expected {expected}"
        );
        assert!(
            (analyzer.bands()[expected] + 6.0).abs() < 1.0,
            "{} dB",
            analyzer.bands()[expected]
        );
        // Silence: every band falls back to the floor, then rests there.
        left.fill(0.0);
        for _ in 0..(2 * RATE as usize / BLOCK) {
            let _ = analyzer.push(&left, &left);
        }
        assert!(
            analyzer
                .bands()
                .iter()
                .all(|level| *level <= SPECTRUM_FLOOR_DB + 0.1),
            "{:?}",
            analyzer.bands()
        );
    }

    #[test]
    fn a_new_target_starts_from_silence_and_silence_is_not_a_spectrum() {
        let mut analyzer = SpectrumAnalyzer::new(RATE);
        analyzer.follow(None);
        let mut left = [0.0_f32; BLOCK];
        let step = TAU * 500.0 / RATE as f32;
        let mut phase = 0.0_f32;
        for _ in 0..(RATE as usize / BLOCK) {
            for sample in &mut left {
                *sample = 0.8 * phase.sin();
                phase += step;
                if phase > TAU {
                    phase -= TAU;
                }
            }
            let _ = analyzer.push(&left, &left);
        }
        assert!(analyzer.bands().iter().any(|level| *level > -10.0));
        analyzer.follow(Some(1));
        assert!(
            analyzer
                .bands()
                .iter()
                .all(|level| *level <= SPECTRUM_FLOOR_DB),
            "a new track starts dark"
        );
        analyzer.reset();
        assert_eq!(&analyzer.shown, &[SPECTRUM_FLOOR_DB; SPECTRUM_BANDS]);
    }

    #[test]
    fn the_fft_and_the_bands_survive_hostile_samples() {
        let mut analyzer = SpectrumAnalyzer::new(1);
        let left = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 1.0e30];
        let right = [0.0; 4];
        // Enough to fill the window and take transforms.
        for _ in 0..(2 * WINDOW / 4) {
            let _ = analyzer.push(&left, &right);
        }
        assert!(analyzer.bands().iter().all(|level| level.is_finite()));
        // Short blocks, empty blocks and a sample rate of zero are errors of the caller,
        // not a reason to panic.
        let empty: [f32; 0] = [];
        let _ = analyzer.push(&empty, &empty);
        let mut odd = SpectrumAnalyzer::new(0);
        let _ = odd.push(&left, &right);
        assert!(odd.bands().iter().all(|level| level.is_finite()));
    }
}
