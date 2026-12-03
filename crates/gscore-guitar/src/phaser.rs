//! A phaser: four all-pass stages whose corner sweeps slowly up and down, mixed with the dry
//! sound, so notches glide through the spectrum. Feedback deepens them. The right side's
//! sweep runs a quarter cycle apart from the left's, so the phaser makes the sound stereo.

use std::f32::consts::{PI, TAU};

/// The knobs of a phaser block.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PhaserKnobs {
    /// How fast the notches sweep, Hz.
    pub rate_hz: f32,
    /// How far they sweep, 0 still to 1 the whole range.
    pub depth: f32,
    /// How much of the stages' output goes round again, 0 to [`crate::knob_ranges::PHASER_FEEDBACK`].
    pub feedback: f32,
    /// The share of the phased sound, 0 dry to 1 only the stages (0.5 the deepest notches).
    pub mix: f32,
}

impl Default for PhaserKnobs {
    fn default() -> Self {
        PhaserKnobs {
            rate_hz: 0.4,
            depth: 0.7,
            feedback: 0.4,
            mix: 0.5,
        }
    }
}

impl PhaserKnobs {
    /// Every value in its range (a hand-edited settings file can hold anything).
    pub fn sanitized(self) -> Self {
        let default = PhaserKnobs::default();
        let ranges = crate::knob_ranges::PHASER_FEEDBACK;
        PhaserKnobs {
            rate_hz: crate::knobs::fit(self.rate_hz, crate::knob_ranges::MOD_RATE, default.rate_hz),
            depth: crate::knobs::fit(self.depth, crate::knob_ranges::DEPTH, default.depth),
            feedback: crate::knobs::fit(self.feedback, ranges, default.feedback),
            mix: crate::knobs::fit(self.mix, crate::knob_ranges::MIX, default.mix),
        }
    }
}

/// The stages per side.
const STAGES: usize = 4;
/// The lowest and highest corner of the sweep, Hz.
const LOW_HZ: f32 = 200.0;
const HIGH_HZ: f32 = 2_400.0;
/// The corner is worked out again every this many samples (a `tan` per sample is wasted).
const STEP: u32 = 8;

/// One side's stages.
#[derive(Debug, Clone, Default)]
struct Side {
    /// Each stage's memory.
    state: [f32; STAGES],
    /// The stages' last output, for the feedback.
    last: f32,
    /// The all-pass coefficient in use.
    coefficient: f32,
    /// The sweep's phase, 0 to 1.
    phase: f32,
}

impl Side {
    fn process(&mut self, x: f32, knobs: &PhaserKnobs) -> f32 {
        let mut signal = x + knobs.feedback * self.last;
        let a = self.coefficient;
        for state in &mut self.state {
            // A first-order all-pass: y = a·x + s; s = x − a·y.
            let y = a * signal + *state;
            *state = signal - a * y;
            signal = y;
        }
        // A stage that blew up (not a number) is started again rather than kept.
        if !signal.is_finite() {
            *self = Side {
                phase: self.phase,
                ..Side::default()
            };
            return x;
        }
        self.last = signal;
        x * (1.0 - knobs.mix) + signal * knobs.mix
    }

    /// The coefficient for the sweep's place now.
    fn retune(&mut self, depth: f32, rate: f32) {
        let sweep = depth * (0.5 - 0.5 * (TAU * self.phase).cos());
        let corner = LOW_HZ * (HIGH_HZ / LOW_HZ).powf(sweep);
        let t = (PI * corner.min(rate * 0.45) / rate).tan();
        self.coefficient = (t - 1.0) / (t + 1.0);
    }
}

/// The phaser of one chain block.
#[derive(Debug, Clone)]
pub(crate) struct Phaser {
    rate: f32,
    knobs: PhaserKnobs,
    left: Side,
    right: Side,
    countdown: u32,
}

impl Phaser {
    /// A phaser for `sample_rate` with `knobs`.
    pub(crate) fn new(sample_rate: f32, knobs: PhaserKnobs) -> Self {
        let mut phaser = Phaser {
            rate: sample_rate.max(1.0),
            knobs: knobs.sanitized(),
            left: Side::default(),
            right: Side {
                phase: 0.25,
                ..Side::default()
            },
            countdown: 0,
        };
        phaser.retune();
        phaser
    }

    /// New knob values, keeping its sweep (no allocation).
    pub(crate) fn set_knobs(&mut self, knobs: PhaserKnobs) {
        self.knobs = knobs.sanitized();
    }

    /// Silence in its stages, the sweep from the start.
    pub(crate) fn reset(&mut self) {
        self.left = Side::default();
        self.right = Side {
            phase: 0.25,
            ..Side::default()
        };
        self.countdown = 0;
        self.retune();
    }

    fn retune(&mut self) {
        self.left.retune(self.knobs.depth, self.rate);
        self.right.retune(self.knobs.depth, self.rate);
    }

    /// One frame through the phaser; the result is stereo.
    pub(crate) fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        if self.countdown == 0 {
            self.retune();
            self.countdown = STEP;
        }
        self.countdown = self.countdown.saturating_sub(1);
        let step = self.knobs.rate_hz / self.rate;
        self.left.phase = (self.left.phase + step).fract();
        self.right.phase = (self.right.phase + step).fract();
        let knobs = self.knobs;
        (
            self.left.process(left, &knobs),
            self.right.process(right, &knobs),
        )
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::indexing_slicing, clippy::arithmetic_side_effects)]

    use super::*;

    const RATE: f32 = 48_000.0;

    /// The level of a sine at `hz` after the phaser, held still at the sweep's bottom.
    fn level_at(hz: f32, mix: f32) -> f32 {
        let mut phaser = Phaser::new(
            RATE,
            PhaserKnobs {
                rate_hz: crate::knob_ranges::MOD_RATE.0,
                depth: 0.0,
                feedback: 0.0,
                mix,
            },
        );
        let out: Vec<f32> = (0..9_600)
            .map(|i| phaser.process((TAU * hz * i as f32 / RATE).sin(), 0.0).0)
            .collect();
        // The level as a sine's amplitude from its RMS: a high sine has too few samples
        // per cycle for its peak to be among them.
        let tail = &out[4_800..];
        (2.0 * tail.iter().map(|x| x * x).sum::<f32>() / tail.len() as f32).sqrt()
    }

    #[test]
    fn all_pass_stages_keep_the_level_and_the_mix_cuts_a_notch() {
        // Only the stages: every frequency at its level.
        for hz in [100.0, 1_000.0, 6_000.0] {
            assert!((level_at(hz, 1.0) - 1.0).abs() < 0.02, "{hz} Hz");
        }
        // Half and half: four stages turn a frequency by 360° at the corner (200 Hz), and
        // by 180° where each stage turns it by 45°, at tan(22.5°) ≈ 0.414 of the corner:
        // there the two halves cancel.
        let notch = level_at(LOW_HZ * (PI / 8.0).tan(), 0.5);
        assert!(notch < 0.1, "a notch below the corner: {notch}");
        assert!(level_at(LOW_HZ, 0.5) > 0.95, "the corner itself passes");
    }

    #[test]
    fn the_sides_sweep_apart_and_nothing_odd_comes_out() {
        let mut phaser = Phaser::new(
            RATE,
            PhaserKnobs {
                rate_hz: 2.0,
                feedback: crate::knob_ranges::PHASER_FEEDBACK.1,
                ..PhaserKnobs::default()
            },
        );
        let mut differ = false;
        for i in 0..48_000 {
            let x = (TAU * 440.0 * i as f32 / RATE).sin();
            let (l, r) = phaser.process(x, x);
            assert!(l.is_finite() && r.is_finite() && l.abs() < 8.0 && r.abs() < 8.0);
            differ |= (l - r).abs() > 0.05;
        }
        assert!(differ, "a stereo sound");
    }
}
