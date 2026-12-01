//! A drive pedal, computed, of one of three kinds ([`DriveKind`]): for guitar an overdrive
//! and a distortion, for bass a modern bass drive. None is a capture of a real pedal.
//!
//! The **overdrive** is a mid-hump pedal: what lies above the Tight knob's low cut is driven
//! into the clipping, the lows pass clean beside it.
//!
//! ```text
//!  in ─┬────────────────────────────────────────────────────┬─► + ─► tone ─► level
//!      └─► low cut (Tight: 90-720 Hz) ─► drive ─► [ 4× soft clip ] ─┘
//! ```
//!
//! On its own it is a warm, mild distortion. In front of a high-gain amp it is the metal
//! player's trick: Drive low and Level up, so the amp is hit hard in the mids. Tight
//! sets how much of the low end goes along: at 1 the classic pedal's 720 Hz, a tight but
//! thin chug (the clipped mids then stand far above the clean lows); lower keeps the low
//! mids and the chug's body in the drive.
//!
//! The **distortion** clips much harder and sends nothing clean past it: the op-amp and
//! diode pedals' thick, compressed fuzz, its Tone a lowpass after the clipping.
//!
//! The **modern bass drive** keeps a bass's low end clean and blends it with a bright,
//! hard-clipped copy of what lies above the Tight cut (the low mids' growl and the strings'
//! clank): Blend 0 is the clean bass alone, 1 the drive alone, an equal-power blend between.
//!
//! ```text
//!  in ─┬───────────────────────────────────────────────────────────────── × clean ─┬─► level
//!      └─► low cut (Tight) ─► presence ─► drive ─► [ 4× hard clip ] ─► tone ─ × driven ┘
//! ```

use crate::amp::{INPUT_PAD, soft};
use crate::filters::Biquad;
use crate::oversample::{FACTOR, Oversampler};

/// The Tight knob's range: the clipping path's low cut, Hz, from 0 (loose: the lows are
/// driven too) to 1 (the classic pedal's 720 Hz). Below it the lows pass the clipping by.
const TIGHT_HZ: (f32, f32) = (90.0, 720.0);
/// The Drive knob's range in dB of the clipping path's gain.
const DRIVE_DB: (f32, f32) = (6.0, 42.0);
/// The Tone knob's range: the lowpass after the pedal, Hz.
const TONE_HZ: (f32, f32) = (900.0, 7_000.0);
/// The clipping's own high cut at the fast rate (the pedal's feedback capacitor), Hz.
const SMOOTH: f32 = 6_500.0;
/// The output's trim, so Level 0 dB at the default Drive is about as loud as the strings
/// without the pedal, as it was before the input was recalibrated (measured on a hard
/// chord; -4 dB until 2026-11-11).
const TRIM_DB: f32 = -12.1;

/// The distortion's ranges: Tight's low cut (Hz), Drive (dB), Tone's lowpass (Hz).
const DISTORTION_TIGHT_HZ: (f32, f32) = (60.0, 400.0);
const DISTORTION_DB: (f32, f32) = (12.0, 50.0);
const DISTORTION_TONE_HZ: (f32, f32) = (700.0, 9_000.0);
/// The distortion's output trim: at the default knobs about as loud as without it.
const DISTORTION_TRIM_DB: f32 = -24.0;
/// The bass drive's ranges: Tight's low cut (Hz), Drive (dB), Tone's lowpass (Hz), and
/// the presence bell before the clipping (Hz, dB) that makes the clank.
const BASS_TIGHT_HZ: (f32, f32) = (80.0, 600.0);
const BASS_DB: (f32, f32) = (24.0, 60.0);
const BASS_TONE_HZ: (f32, f32) = (1_500.0, 9_000.0);
const BASS_PRESENCE: (f32, f32) = (1_800.0, 6.0);
/// How far the bass drive's Tight shelf takes the lows out of the clipping, dB.
const BASS_TIGHT_SHELF_DB: f32 = -18.0;
/// The bass drive's driven copy against its clean one: at the default Drive about as loud.
const BASS_DRIVE_TRIM_DB: f32 = -25.0;

/// The kinds of drive pedal: guitar pedals and a bass pedal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DriveKind {
    /// A mid-hump overdrive: warm, mild, the clean lows beside it.
    #[default]
    Overdrive,
    /// A hard-clipping distortion: thick, compressed, nothing clean past it.
    Distortion,
    /// A modern bass drive: the clean low end blended with a bright, hard growl.
    BassDrive,
}

impl DriveKind {
    /// The guitar pedals, in the order a user interface shows them.
    pub const GUITAR: [DriveKind; 2] = [DriveKind::Overdrive, DriveKind::Distortion];
    /// The bass pedals, in the order a user interface shows them.
    pub const BASS: [DriveKind; 1] = [DriveKind::BassDrive];
    /// Every kind.
    pub const ALL: [DriveKind; 3] = [
        DriveKind::Overdrive,
        DriveKind::Distortion,
        DriveKind::BassDrive,
    ];

    /// Its name.
    pub fn label(self) -> &'static str {
        match self {
            DriveKind::Overdrive => "Overdrive",
            DriveKind::Distortion => "Distortion",
            DriveKind::BassDrive => "Modern Bass Drive",
        }
    }

    /// Whether it is a bass pedal.
    pub fn is_bass(self) -> bool {
        self == DriveKind::BassDrive
    }

    /// Whether it has a Blend knob (the clean signal beside the driven one).
    pub fn has_blend(self) -> bool {
        self == DriveKind::BassDrive
    }
}

/// The knobs of a drive block.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DriveKnobs {
    /// The kind of pedal.
    pub kind: DriveKind,
    /// How hard the clipping is driven, 0 to 1.
    pub drive: f32,
    /// The tone, 0 dark to 1 bright.
    pub tone: f32,
    /// The output level in dB.
    pub level_db: f32,
    /// How much of the low end stays out of the clipping, 0 loose to 1 tight (see
    /// [`TIGHT_HZ`]).
    pub tight: f32,
    /// The bass drive's share of the driven copy against the clean bass, 0 to 1 (the
    /// other kinds have no Blend).
    pub blend: f32,
}

impl Default for DriveKnobs {
    fn default() -> Self {
        DriveKnobs {
            kind: DriveKind::default(),
            drive: 0.3,
            tone: 0.5,
            level_db: 0.0,
            tight: 0.5,
            blend: 0.5,
        }
    }
}

/// A hard clip with a short knee, reaching ±1: the distortion's diodes after the op-amp,
/// the bass drive's.
fn hard(x: f32) -> f32 {
    let x = x.clamp(-8.0, 8.0);
    let x4 = x * x * x * x;
    x / (1.0 + x4).sqrt().sqrt()
}

/// One channel of the pedal.
#[derive(Debug, Clone)]
pub(crate) struct Drive {
    rate: f32,
    kind: DriveKind,
    gain: f32,
    out: f32,
    /// The bass drive's clean and driven shares.
    clean: f32,
    driven: f32,
    hump: Biquad,
    presence: Biquad,
    smooth: Biquad,
    tone: Biquad,
    oversampler: Oversampler,
}

impl Drive {
    /// A pedal for `sample_rate` with `knobs`. Allocates nothing.
    pub(crate) fn new(sample_rate: f32, knobs: DriveKnobs) -> Self {
        let rate = sample_rate.max(1.0);
        let mut drive = Drive {
            rate,
            kind: knobs.kind,
            gain: 1.0,
            out: 1.0,
            clean: 0.0,
            driven: 1.0,
            hump: Biquad::default(),
            presence: Biquad::default(),
            smooth: Biquad::default(),
            tone: Biquad::default(),
            oversampler: Oversampler::new(rate),
        };
        drive.set_knobs(knobs);
        drive
    }

    /// New knob values, keeping what it is playing.
    pub(crate) fn set_knobs(&mut self, knobs: DriveKnobs) {
        let rate = self.rate;
        let share = knobs.drive.clamp(0.0, 1.0);
        let tight = knobs.tight.clamp(0.0, 1.0);
        let tone = knobs.tone.clamp(0.0, 1.0);
        let between = |(low, high): (f32, f32), at: f32| low + (high - low) * at;
        let sweep = |(low, high): (f32, f32), at: f32| low * (high / low).powf(at);
        let (drive_db, tight_hz, tone_hz, trim_db) = match knobs.kind {
            DriveKind::Overdrive => (DRIVE_DB, TIGHT_HZ, TONE_HZ, TRIM_DB),
            DriveKind::Distortion => (
                DISTORTION_DB,
                DISTORTION_TIGHT_HZ,
                DISTORTION_TONE_HZ,
                DISTORTION_TRIM_DB,
            ),
            // The trim is the clean bass's: it passes as loud as it came.
            DriveKind::BassDrive => (BASS_DB, BASS_TIGHT_HZ, BASS_TONE_HZ, 0.0),
        };
        self.gain = 10.0_f32.powf(between(drive_db, share) / 20.0);
        self.out = 10.0_f32.powf((trim_db + knobs.level_db) / 20.0) / INPUT_PAD;
        // A first-order-like low cut: gentle, as the pedals' are. The bass drive's is a
        // low shelf instead: a highpass turns a low note's fundamental round against the
        // clean one beside it, and the blend cancelled it (9 dB on a low A at full Drive).
        let corner = sweep(tight_hz, tight);
        let hump = if knobs.kind == DriveKind::BassDrive {
            Biquad::shelf(rate, corner, BASS_TIGHT_SHELF_DB, false)
        } else {
            Biquad::highpass(rate, corner, 0.5)
        };
        self.hump = self.hump.retuned(hump);
        self.presence =
            self.presence
                .retuned(Biquad::peaking(rate, BASS_PRESENCE.0, 0.8, BASS_PRESENCE.1));
        self.smooth = self
            .smooth
            .retuned(Biquad::lowpass(rate * FACTOR as f32, SMOOTH, 0.6));
        self.tone = self
            .tone
            .retuned(Biquad::lowpass(rate, sweep(tone_hz, tone), 0.6));
        // An equal-power blend: at noon both halves at -3 dB, as loud as either alone.
        let angle = knobs.blend.clamp(0.0, 1.0) * std::f32::consts::FRAC_PI_2;
        self.clean = angle.cos();
        self.driven = angle.sin() * 10.0_f32.powf(BASS_DRIVE_TRIM_DB / 20.0);
        self.kind = knobs.kind;
    }

    /// Silence in every filter.
    pub(crate) fn reset(&mut self) {
        for filter in [
            &mut self.hump,
            &mut self.presence,
            &mut self.smooth,
            &mut self.tone,
        ] {
            filter.reset();
        }
        self.oversampler.reset();
    }

    /// One sample through the pedal.
    pub(crate) fn process(&mut self, x: f32) -> f32 {
        let x = x * INPUT_PAD;
        let smooth = &mut self.smooth;
        match self.kind {
            DriveKind::Overdrive => {
                let driven = self.hump.process(x) * self.gain;
                // Symmetric, as two diodes clip: odd harmonics, the pedal's edge.
                let clipped = self
                    .oversampler
                    .run(driven, |value| smooth.process(soft(value)));
                self.tone.process(x + clipped) * self.out
            }
            DriveKind::Distortion => {
                let driven = self.hump.process(x) * self.gain;
                let clipped = self
                    .oversampler
                    .run(driven, |value| smooth.process(hard(value)));
                self.tone.process(clipped) * self.out
            }
            DriveKind::BassDrive => {
                let driven = self.presence.process(self.hump.process(x)) * self.gain;
                // A little lopsided: the growl's even harmonics.
                let clipped = self.oversampler.run(driven, |value| {
                    smooth.process(hard(value + 0.1) - hard(0.1))
                });
                (x * self.clean + self.tone.process(clipped) * self.driven) * self.out
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::indexing_slicing, clippy::arithmetic_side_effects)]

    use std::f32::consts::TAU;

    use super::*;

    const RATE: f32 = 48_000.0;

    /// The level of `frequency` (Hz) in `signal` at `rate` (one DFT bin), for tests.
    fn tone_level(signal: &[f32], frequency: f32, rate: f32) -> f32 {
        let (mut re, mut im) = (0.0_f32, 0.0_f32);
        for (i, x) in signal.iter().enumerate() {
            let phase = TAU * frequency * i as f32 / rate;
            re += x * phase.cos();
            im += x * phase.sin();
        }
        2.0 * re.hypot(im) / signal.len().max(1) as f32
    }

    fn sine(frequency: f32, level: f32) -> Vec<f32> {
        (0..24_000)
            .map(|i| level * (TAU * frequency * i as f32 / RATE).sin())
            .collect()
    }

    fn run(knobs: DriveKnobs, input: &[f32]) -> Vec<f32> {
        let mut drive = Drive::new(RATE, knobs);
        input.iter().map(|&x| drive.process(x)).collect()
    }

    fn distortion(signal: &[f32], frequency: f32) -> f32 {
        let tail = &signal[12_000..];
        let harmonics: f32 = (2..8)
            .map(|h| tone_level(tail, frequency * h as f32, RATE))
            .sum();
        harmonics / tone_level(tail, frequency, RATE).max(1e-9)
    }

    /// A string's level: a hard chord sustains at about 0.04 RMS.
    const STRING: f32 = 0.06;

    #[test]
    fn tight_keeps_the_lows_clean_and_loose_drives_them() {
        let full = |tight: f32| DriveKnobs {
            drive: 1.0,
            tone: 1.0,
            tight,
            ..DriveKnobs::default()
        };
        // An open low E (82 Hz) against a note in the mids (1 kHz's neighbour, 880 Hz).
        let low = |tight| distortion(&run(full(tight), &sine(82.0, STRING)), 82.0);
        let mid = distortion(&run(full(1.0), &sine(880.0, STRING)), 880.0);
        assert!(mid > 3.0 * low(1.0), "tight: mids {mid}, lows {}", low(1.0));
        assert!(low(0.0) > 3.0 * low(1.0), "loose: the lows are driven too");
        // And more drive, more distortion.
        let little = DriveKnobs {
            drive: 0.0,
            tone: 1.0,
            ..DriveKnobs::default()
        };
        assert!(mid > distortion(&run(little, &sine(880.0, STRING)), 880.0));
    }

    fn rms(s: &[f32]) -> f32 {
        (s.iter().map(|x| x * x).sum::<f32>() / s.len() as f32).sqrt()
    }

    #[test]
    fn every_kind_about_as_loud_as_without_it_and_silent_in_silence() {
        let input = sine(330.0, STRING);
        for kind in DriveKind::ALL {
            let knobs = DriveKnobs {
                kind,
                ..DriveKnobs::default()
            };
            let ratio = rms(&run(knobs, &input)[12_000..]) / rms(&input);
            assert!((0.5..2.0).contains(&ratio), "{kind:?}: {ratio}");
            assert!(
                run(knobs, &[0.0; 4_800]).iter().all(|x| x.abs() < 1e-6),
                "{kind:?}"
            );
        }
    }

    #[test]
    fn the_kinds_are_grouped_for_guitar_and_bass() {
        let mut grouped: Vec<DriveKind> = DriveKind::GUITAR.to_vec();
        grouped.extend(DriveKind::BASS);
        assert_eq!(grouped, DriveKind::ALL);
        assert!(DriveKind::GUITAR.iter().all(|kind| !kind.is_bass()));
        assert!(
            DriveKind::BASS
                .iter()
                .all(|kind| kind.is_bass() && kind.has_blend())
        );
    }

    #[test]
    fn the_distortion_clips_harder_than_the_overdrive() {
        let input = sine(880.0, STRING);
        let at = |kind| {
            let knobs = DriveKnobs {
                kind,
                drive: 0.5,
                tone: 1.0,
                ..DriveKnobs::default()
            };
            distortion(&run(knobs, &input), 880.0)
        };
        let (overdrive, distortion) = (at(DriveKind::Overdrive), at(DriveKind::Distortion));
        assert!(
            distortion > 1.5 * overdrive,
            "{distortion} against {overdrive}"
        );
    }

    #[test]
    fn the_bass_drive_blends_a_growl_with_the_clean_low_end() {
        // 40 Hz: a whole number of periods in the measured part.
        let low_e = sine(40.0, 0.1);
        let knobs = |blend: f32, drive: f32| DriveKnobs {
            kind: DriveKind::BassDrive,
            drive,
            blend,
            ..DriveKnobs::default()
        };
        // Blend 0: the clean bass alone, as it came.
        let clean = run(knobs(0.0, 1.0), &low_e);
        assert!(distortion(&clean, 40.0) < 0.01);
        assert!((rms(&clean[12_000..]) / rms(&low_e[12_000..]) - 1.0).abs() < 0.05);
        // Up: what lies above Tight growls (a string's overtones; 320 Hz here), and the
        // low fundamental stays (the driven copy does not cancel it).
        let full = tone_level(&clean[12_000..], 40.0, RATE);
        let overtone = sine(320.0, 0.1);
        for drive in [0.3, 0.6, 1.0] {
            let growl = distortion(&run(knobs(0.5, drive), &overtone), 320.0);
            assert!(growl > 0.1, "drive {drive}: {growl}");
            let blended = run(knobs(0.5, drive), &low_e);
            let kept = tone_level(&blended[12_000..], 40.0, RATE) / full;
            assert!(kept > 0.6, "drive {drive}: the fundamental at {kept}");
        }
    }
}
