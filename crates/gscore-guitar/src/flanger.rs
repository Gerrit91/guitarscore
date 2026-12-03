//! A flanger: a very short delay that sweeps slowly, mixed with the dry sound, with some of
//! its output fed back, so a comb of notches glides up and down (the "jet"). The right
//! side's sweep runs a quarter cycle apart from the left's, so the flanger makes the sound
//! stereo.
//!
//! Ring-buffer index arithmetic only, bounded by the buffer length: the module allows the
//! arithmetic lint for that (no value can leave the buffer, and nothing panics).

#![allow(clippy::arithmetic_side_effects)]

use std::f32::consts::TAU;

/// The knobs of a flanger block.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FlangerKnobs {
    /// How fast the delay sweeps, Hz.
    pub rate_hz: f32,
    /// How far it sweeps, ms above [`FLANGER_MIN_MS`].
    pub depth_ms: f32,
    /// How much of the delayed sound comes back, negative for the hollow sound.
    pub feedback: f32,
    /// The share of the delayed sound, 0 dry to 1 only the delay (0.5 the deepest comb).
    pub mix: f32,
}

/// The shortest delay of the sweep, ms.
pub const FLANGER_MIN_MS: f32 = 0.3;

impl Default for FlangerKnobs {
    fn default() -> Self {
        FlangerKnobs {
            rate_hz: 0.25,
            depth_ms: 2.0,
            feedback: 0.5,
            mix: 0.5,
        }
    }
}

impl FlangerKnobs {
    /// Every value in its range (a hand-edited settings file can hold anything).
    pub fn sanitized(self) -> Self {
        let default = FlangerKnobs::default();
        FlangerKnobs {
            rate_hz: crate::knobs::fit(self.rate_hz, crate::knob_ranges::MOD_RATE, default.rate_hz),
            depth_ms: crate::knobs::fit(
                self.depth_ms,
                crate::knob_ranges::FLANGER_DEPTH,
                default.depth_ms,
            ),
            feedback: crate::knobs::fit(
                self.feedback,
                crate::knob_ranges::FLANGER_FEEDBACK,
                default.feedback,
            ),
            mix: crate::knobs::fit(self.mix, crate::knob_ranges::MIX, default.mix),
        }
    }
}

/// One side's delay line.
#[derive(Debug, Clone)]
struct Line {
    buffer: Vec<f32>,
    at: usize,
    /// The sweep's phase, 0 to 1.
    phase: f32,
}

impl Line {
    fn new(frames: usize, phase: f32) -> Self {
        Line {
            buffer: vec![0.0; frames.max(4)],
            at: 0,
            phase,
        }
    }

    /// The sound `delay` samples back (linear interpolation), before this sample is written.
    fn read(&self, delay: f32) -> f32 {
        let length = self.buffer.len();
        let delay = delay.clamp(1.0, (length - 2) as f32);
        let whole = delay.floor();
        let fraction = delay - whole;
        let back = whole as usize;
        let first = (self.at + length - back) % length;
        let second = (first + length - 1) % length;
        let a = self.buffer.get(first).copied().unwrap_or(0.0);
        let b = self.buffer.get(second).copied().unwrap_or(0.0);
        a * (1.0 - fraction) + b * fraction
    }

    fn write(&mut self, x: f32) {
        let length = self.buffer.len();
        if let Some(slot) = self.buffer.get_mut(self.at) {
            *slot = x;
        }
        self.at = (self.at + 1) % length;
    }

    fn process(&mut self, x: f32, delay: f32, knobs: &FlangerKnobs) -> f32 {
        let delayed = self.read(delay);
        let fed = x + knobs.feedback * delayed;
        // A line that blew up (not a number) is silenced rather than kept.
        if !fed.is_finite() {
            self.buffer.fill(0.0);
            return x;
        }
        self.write(fed);
        x * (1.0 - knobs.mix) + delayed * knobs.mix
    }
}

/// The flanger of one chain block.
#[derive(Debug, Clone)]
pub(crate) struct Flanger {
    rate: f32,
    knobs: FlangerKnobs,
    left: Line,
    right: Line,
}

impl Flanger {
    /// A flanger for `sample_rate` with `knobs`. Allocates (off the audio thread).
    pub(crate) fn new(sample_rate: f32, knobs: FlangerKnobs) -> Self {
        let rate = sample_rate.max(1.0);
        let longest = FLANGER_MIN_MS + crate::knob_ranges::FLANGER_DEPTH.1;
        let frames = (rate * longest / 1_000.0).ceil() as usize + 4;
        Flanger {
            rate,
            knobs: knobs.sanitized(),
            left: Line::new(frames, 0.0),
            right: Line::new(frames, 0.25),
        }
    }

    /// New knob values, keeping what it is playing (no allocation).
    pub(crate) fn set_knobs(&mut self, knobs: FlangerKnobs) {
        self.knobs = knobs.sanitized();
    }

    /// Silence in its lines, the sweep from the start.
    pub(crate) fn reset(&mut self) {
        self.left.buffer.fill(0.0);
        self.right.buffer.fill(0.0);
        self.left.phase = 0.0;
        self.right.phase = 0.25;
    }

    /// One frame through the flanger; the result is stereo.
    pub(crate) fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        let knobs = self.knobs;
        let samples = self.rate / 1_000.0;
        let delay = |phase: f32| {
            let sweep = 0.5 - 0.5 * (TAU * phase).cos();
            (FLANGER_MIN_MS + knobs.depth_ms * sweep) * samples
        };
        let out_l = self.left.process(left, delay(self.left.phase), &knobs);
        let out_r = self.right.process(right, delay(self.right.phase), &knobs);
        let step = knobs.rate_hz / self.rate;
        self.left.phase = (self.left.phase + step).fract();
        self.right.phase = (self.right.phase + step).fract();
        (out_l, out_r)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::indexing_slicing)]

    use super::*;

    const RATE: f32 = 48_000.0;

    #[test]
    fn a_still_flanger_combs_the_spectrum() {
        // Held at its shortest delay (no depth, no feedback, half mix): a comb whose
        // first notch is where the delay is half a period, 1 / (2 · 0.3 ms) ≈ 1667 Hz.
        let level = |hz: f32| {
            let mut flanger = Flanger::new(
                RATE,
                FlangerKnobs {
                    rate_hz: crate::knob_ranges::MOD_RATE.0,
                    depth_ms: 0.0,
                    feedback: 0.0,
                    mix: 0.5,
                },
            );
            let out: Vec<f32> = (0..4_800)
                .map(|i| flanger.process((TAU * hz * i as f32 / RATE).sin(), 0.0).0)
                .collect();
            out[2_400..]
                .iter()
                .fold(0.0_f32, |peak, x| peak.max(x.abs()))
        };
        assert!(level(1_000.0 / (2.0 * FLANGER_MIN_MS)) < 0.1, "a notch");
        assert!(level(100.0) > 0.9, "low notes pass");
    }

    #[test]
    fn full_feedback_stays_bounded_and_the_sides_differ() {
        let mut flanger = Flanger::new(
            RATE,
            FlangerKnobs {
                rate_hz: 1.0,
                feedback: crate::knob_ranges::FLANGER_FEEDBACK.1,
                ..FlangerKnobs::default()
            },
        );
        let mut differ = false;
        for i in 0..96_000 {
            let x = (TAU * 330.0 * i as f32 / RATE).sin();
            let (l, r) = flanger.process(x, x);
            assert!(l.is_finite() && r.is_finite() && l.abs() < 12.0 && r.abs() < 12.0);
            differ |= (l - r).abs() > 0.05;
        }
        assert!(differ, "a stereo sound");
    }
}
