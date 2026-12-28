//! A song's loudness as a listener hears it: the integrated loudness of ITU-R BS.1770
//! (K-weighted, gated), in LUFS, as streaming services measure it to play every song
//! about as loud. [`LoudnessMeter`] takes the samples as they come (an offline render
//! never has to keep the whole song); [`integrated_loudness`] measures a finished signal;
//! [`measure_loudness`] renders a song offline and measures it.

use gscore_play::{PlayError, Sequence, StringKind};

use crate::synth::SoundBank;
use crate::wav::{BusChoices, ChainChoice, PartChoice, RoomChoice, StemPart};

/// The loudness of a block that counts as silence (BS.1770's absolute gate), LUFS.
const ABSOLUTE_GATE: f64 = -70.0;
/// How far under the ungated mean a block still counts (the relative gate), LU.
const RELATIVE_GATE: f64 = 10.0;
/// The offset in the standard's loudness formula, LU.
const OFFSET: f64 = -0.691;

/// One biquad section (direct form I).
#[derive(Debug, Clone, Copy)]
struct Biquad {
    b: [f32; 3],
    a: [f32; 2],
    x: [f32; 2],
    y: [f32; 2],
}

impl Biquad {
    fn run(&mut self, x: f32) -> f32 {
        let [b0, b1, b2] = self.b;
        let [a1, a2] = self.a;
        let y = b0 * x + b1 * self.x[0] + b2 * self.x[1] - a1 * self.y[0] - a2 * self.y[1];
        self.x = [x, self.x[0]];
        self.y = [y, self.y[0]];
        y
    }
}

/// BS.1770's K-weighting at `rate`: a high shelf (+4 dB above about 1.5 kHz, the head)
/// and a high pass at about 38 Hz.
fn k_weighting(rate: f32) -> [Biquad; 2] {
    use std::f32::consts::PI;
    // The filter design of the standard's reference code (pyloudnorm, libebur128).
    let (f0, gain_db, q) = (1_681.974_5_f32, 3.999_843_8_f32, 0.707_175_25_f32);
    let k = (PI * f0 / rate).tan();
    let vh = 10.0_f32.powf(gain_db / 20.0);
    let vb = vh.powf(0.499_666_8);
    let a0 = 1.0 + k / q + k * k;
    let shelf = Biquad {
        b: [
            (vh + vb * k / q + k * k) / a0,
            2.0 * (k * k - vh) / a0,
            (vh - vb * k / q + k * k) / a0,
        ],
        a: [2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0],
        x: [0.0; 2],
        y: [0.0; 2],
    };
    let (f0, q) = (38.135_47_f32, 0.500_327_04_f32);
    let k = (PI * f0 / rate).tan();
    let a0 = 1.0 + k / q + k * k;
    let high_pass = Biquad {
        b: [1.0, -2.0, 1.0],
        a: [2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0],
        x: [0.0; 2],
        y: [0.0; 2],
    };
    [shelf, high_pass]
}

/// Measures the integrated loudness of a stereo signal fed to it piece by piece.
///
/// The standard's gating blocks are 400 ms long and overlap by 75 %, so the meter keeps
/// only the K-weighted energy of each 100 ms step (eight bytes per step: a long song
/// costs a few kilobytes) and joins four steps into a block when asked.
#[derive(Debug, Clone)]
pub struct LoudnessMeter {
    left: [Biquad; 2],
    right: [Biquad; 2],
    /// Frames in one step (a quarter of a gating block).
    step: usize,
    /// The energy of the step being filled, and how many frames it has.
    energy: f64,
    filled: usize,
    /// The energy of every finished step.
    steps: Vec<f64>,
}

impl LoudnessMeter {
    /// A meter for a signal at `sample_rate` (frames a second).
    pub fn new(sample_rate: u32) -> Self {
        let rate = sample_rate.max(1) as f32;
        LoudnessMeter {
            left: k_weighting(rate),
            right: k_weighting(rate),
            step: (sample_rate / 10).max(1) as usize,
            energy: 0.0,
            filled: 0,
            steps: Vec::new(),
        }
    }

    /// Takes one frame. NaN and infinities count as silence.
    pub fn push(&mut self, left: f32, right: f32) {
        let finite = |s: f32| if s.is_finite() { s } else { 0.0 };
        let [shelf, high_pass] = &mut self.left;
        let l = high_pass.run(shelf.run(finite(left)));
        let [shelf, high_pass] = &mut self.right;
        let r = high_pass.run(shelf.run(finite(right)));
        self.energy += f64::from(l * l) + f64::from(r * r);
        self.filled += 1;
        if self.filled >= self.step {
            self.steps.push(self.energy);
            self.energy = 0.0;
            self.filled = 0;
        }
    }

    /// The integrated loudness of everything pushed so far (LUFS), or `None` while it is
    /// silent or shorter than one gating block.
    pub fn integrated(&self) -> Option<f32> {
        let block = (self.step * 4) as f64;
        let powers: Vec<f64> = self
            .steps
            .windows(4)
            .map(|four| four.iter().sum::<f64>() / block)
            .collect();
        let loudness = |power: f64| OFFSET + 10.0 * power.max(1e-20).log10();
        let mean = |blocks: &[f64]| blocks.iter().sum::<f64>() / blocks.len().max(1) as f64;
        let absolute: Vec<f64> = powers
            .into_iter()
            .filter(|&p| loudness(p) > ABSOLUTE_GATE)
            .collect();
        if absolute.is_empty() {
            return None;
        }
        let relative_gate = loudness(mean(&absolute)) - RELATIVE_GATE;
        let gated: Vec<f64> = absolute
            .into_iter()
            .filter(|&p| loudness(p) > relative_gate)
            .collect();
        Some(loudness(mean(&gated)) as f32)
    }
}

/// The integrated loudness of a stereo signal at `sample_rate` (LUFS), or `None` when it
/// is silent or shorter than one gating block (400 ms).
pub fn integrated_loudness(left: &[f32], right: &[f32], sample_rate: u32) -> Option<f32> {
    let mut meter = LoudnessMeter::new(sample_rate);
    for (&l, &r) in left.iter().zip(right) {
        meter.push(l, r);
    }
    meter.integrated()
}

/// What [`measure_loudness`] renders: the same choices as [`crate::write_wav_with`].
#[derive(Debug, Clone, Copy)]
pub struct RenderChoices<'a> {
    /// Each kind's default string model.
    pub models: &'a [(StringKind, gscore_guitar::StringModel)],
    /// The tracks with a string model of their own.
    pub track_models: &'a [(usize, gscore_guitar::StringModel)],
    /// The tracks' effect chains.
    pub chains: &'a [ChainChoice],
    /// The tracks' input trims, dB.
    pub trims: &'a [(usize, f32)],
    /// The drum kits' rooms.
    pub rooms: &'a [RoomChoice],
    /// The drum tracks' recorded kits.
    pub kits: &'a [(usize, gscore_play::RecordedDrums)],
    /// The drum parts' chains.
    pub parts: &'a [PartChoice],
    /// The mixer's buses and the master.
    pub buses: &'a BusChoices,
}

impl<'a> RenderChoices<'a> {
    /// Every track with its preset sound and no chain, through `buses`. Name what differs
    /// with `RenderChoices { chains, ..RenderChoices::plain(buses) }`.
    pub fn plain(buses: &'a BusChoices) -> Self {
        RenderChoices {
            models: &[],
            track_models: &[],
            chains: &[],
            trims: &[],
            rooms: &[],
            kits: &[],
            parts: &[],
            buses,
        }
    }
}

/// Renders `sequence` offline as [`crate::write_wav_with`] would and measures its
/// integrated loudness (LUFS; `Ok(None)`: it is silent). `keep_going` is asked now and
/// then: once it says no, the render stops with an error (a newer edit made the
/// measurement stale).
pub fn measure_loudness(
    sequence: &Sequence,
    bank: &SoundBank,
    sample_rate: u32,
    choices: &RenderChoices<'_>,
    keep_going: &dyn Fn() -> bool,
) -> Result<Option<f32>, PlayError> {
    let mut meter = LoudnessMeter::new(sample_rate);
    let mut frames = 0_u32;
    crate::wav::render_part_with(
        sequence,
        bank,
        sample_rate,
        choices,
        StemPart::Tracks,
        // In the background while the song may be playing: one core is enough.
        crate::wav::Cores::One,
        &mut |_| std::ops::ControlFlow::Continue(()),
        &mut |left, right| {
            meter.push(left, right);
            frames = frames.wrapping_add(1);
            // About every tenth of a second at 48 kHz.
            if frames.is_multiple_of(4_096) && !keep_going() {
                return Err(PlayError::Device(
                    "the measurement was cancelled".to_owned(),
                ));
            }
            Ok(())
        },
    )?;
    Ok(meter.integrated())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use super::*;

    const RATE: u32 = 48_000;

    fn sine(frequency: f32, amplitude: f32, seconds: f32) -> Vec<f32> {
        (0..(seconds * RATE as f32) as usize)
            .map(|i| amplitude * (std::f32::consts::TAU * frequency * i as f32 / RATE as f32).sin())
            .collect()
    }

    #[test]
    fn a_sine_in_both_channels_reads_its_peak_level() {
        // EBU Tech 3341's check: a 1 kHz sine at -23 dBFS in both channels reads -23 LUFS;
        // at -20 dBFS (amplitude 0.1) it reads -20.
        let tone = sine(997.0, 0.1, 5.0);
        let lufs = integrated_loudness(&tone, &tone, RATE).unwrap();
        assert!((lufs - -20.0).abs() < 0.2, "{lufs}");
    }

    #[test]
    fn twice_the_amplitude_is_six_db_louder_and_silence_is_none() {
        let quiet = sine(440.0, 0.05, 3.0);
        let loud = sine(440.0, 0.1, 3.0);
        let a = integrated_loudness(&quiet, &quiet, RATE).unwrap();
        let b = integrated_loudness(&loud, &loud, RATE).unwrap();
        assert!((b - a - 6.02).abs() < 0.05, "{a} {b}");
        let silence = vec![0.0; RATE as usize * 2];
        assert_eq!(integrated_loudness(&silence, &silence, RATE), None);
        assert_eq!(
            integrated_loudness(&loud[..1_000], &loud[..1_000], RATE),
            None
        );
    }

    #[test]
    fn long_silences_do_not_pull_the_loudness_down() {
        // The gates leave out the pauses: a song with a long quiet intro is as loud as
        // its music.
        let tone = sine(440.0, 0.1, 3.0);
        let mut gappy = vec![0.0; RATE as usize * 6];
        gappy.extend_from_slice(&tone);
        let plain = integrated_loudness(&tone, &tone, RATE).unwrap();
        let with_gap = integrated_loudness(&gappy, &gappy, RATE).unwrap();
        assert!((plain - with_gap).abs() < 0.4, "{plain} {with_gap}");
    }

    #[test]
    fn hostile_samples_are_silence() {
        let mut meter = LoudnessMeter::new(RATE);
        for _ in 0..RATE {
            meter.push(f32::NAN, f32::INFINITY);
        }
        assert_eq!(meter.integrated(), None);
        assert_eq!(LoudnessMeter::new(0).integrated(), None);
    }

    /// A song of a few bars rendered and measured with `loudness_db`.
    fn measured(loudness_db: f32, keep_going: &dyn Fn() -> bool) -> Result<Option<f32>, PlayError> {
        use gscore_model::testing::{self, TestNote};

        let bytes = crate::testing::sine_soundfont("Sine");
        let bank = SoundBank::from_bytes(&bytes).unwrap();
        let notes = [TestNote::new(1, 5)];
        let song = testing::song_with_notes(&[(4, &notes), (4, &notes), (4, &notes)]).unwrap();
        let sequence = Sequence::new(&song, None).unwrap();
        let buses = BusChoices {
            loudness_db,
            ..BusChoices::default()
        };
        let choices = RenderChoices {
            models: &[],
            track_models: &[],
            chains: &[],
            trims: &[],
            rooms: &[],
            kits: &[],
            parts: &[],
            buses: &buses,
        };
        measure_loudness(&sequence, &bank, 16_000, &choices, keep_going)
    }

    #[test]
    fn a_rendered_song_is_measured_and_its_loudness_gain_is_heard() {
        let plain = measured(0.0, &|| true).unwrap().unwrap();
        let louder = measured(6.0, &|| true).unwrap().unwrap();
        assert!((louder - plain - 6.0).abs() < 0.3, "{plain} {louder}");
        // Past the range it stops at the most.
        let most = measured(40.0, &|| true).unwrap().unwrap();
        let (_, high) = crate::LOUDNESS_RANGE_DB;
        assert!((most - plain - high).abs() < 0.5, "{plain} {most}");
        // NaN is no gain.
        let nan = measured(f32::NAN, &|| true).unwrap().unwrap();
        assert!((nan - plain).abs() < 0.01, "{plain} {nan}");
    }

    #[test]
    fn a_cancelled_measurement_stops_with_an_error() {
        assert!(measured(0.0, &|| false).is_err());
    }
}
