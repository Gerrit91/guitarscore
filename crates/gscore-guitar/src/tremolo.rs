//! A tremolo: the volume swells and dips at a steady rate, as an amp's tremolo circuit does.
//! Both sides move together, so a mono signal stays mono.

use std::f32::consts::TAU;

/// The knobs of a tremolo block.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TremoloKnobs {
    /// How fast the volume pulses, Hz.
    pub rate_hz: f32,
    /// How deep it dips, 0 not at all to 1 down to silence.
    pub depth: f32,
}

impl Default for TremoloKnobs {
    fn default() -> Self {
        TremoloKnobs {
            rate_hz: 5.0,
            depth: 0.5,
        }
    }
}

impl TremoloKnobs {
    /// Every value in its range (a hand-edited settings file can hold anything).
    pub fn sanitized(self) -> Self {
        let default = TremoloKnobs::default();
        TremoloKnobs {
            rate_hz: crate::knobs::fit(
                self.rate_hz,
                crate::knob_ranges::TREMOLO_RATE,
                default.rate_hz,
            ),
            depth: crate::knobs::fit(self.depth, crate::knob_ranges::DEPTH, default.depth),
        }
    }
}

/// The tremolo of one chain block.
#[derive(Debug, Clone)]
pub(crate) struct Tremolo {
    rate: f32,
    knobs: TremoloKnobs,
    /// The pulse's phase, 0 to 1 (0 is full volume).
    phase: f32,
}

impl Tremolo {
    /// A tremolo for `sample_rate` with `knobs`.
    pub(crate) fn new(sample_rate: f32, knobs: TremoloKnobs) -> Self {
        Tremolo {
            rate: sample_rate.max(1.0),
            knobs: knobs.sanitized(),
            phase: 0.0,
        }
    }

    /// New knob values, keeping the pulse where it is (no allocation).
    pub(crate) fn set_knobs(&mut self, knobs: TremoloKnobs) {
        self.knobs = knobs.sanitized();
    }

    /// The pulse from the top again.
    pub(crate) fn reset(&mut self) {
        self.phase = 0.0;
    }

    /// One frame through the tremolo.
    pub(crate) fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        // A smooth swell: full volume at phase 0, the deepest dip half a cycle later.
        let dip = 0.5 - 0.5 * (TAU * self.phase).cos();
        let gain = 1.0 - self.knobs.depth * dip;
        self.phase = (self.phase + self.knobs.rate_hz / self.rate).fract();
        (left * gain, right * gain)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::indexing_slicing, clippy::arithmetic_side_effects)]

    use super::*;

    const RATE: f32 = 48_000.0;

    #[test]
    fn the_volume_pulses_at_the_rate_and_dips_by_the_depth() {
        let mut tremolo = Tremolo::new(
            RATE,
            TremoloKnobs {
                rate_hz: 4.0,
                depth: 0.6,
            },
        );
        let gains: Vec<f32> = (0..24_000).map(|_| tremolo.process(1.0, 1.0).0).collect();
        // A quarter-second cycle (12 000 samples): full at its start, lowest in its middle.
        assert!((gains[0] - 1.0).abs() < 1e-4);
        assert!(
            (gains[12_000] - 1.0).abs() < 1e-3,
            "back up after one cycle"
        );
        let lowest = gains.iter().copied().fold(1.0_f32, f32::min);
        assert!((lowest - 0.4).abs() < 1e-3, "dips by 0.6: {lowest}");
        assert!((gains[6_000] - 0.4).abs() < 1e-3, "the dip halfway");
    }

    #[test]
    fn no_depth_passes_the_signal() {
        let mut tremolo = Tremolo::new(
            RATE,
            TremoloKnobs {
                depth: 0.0,
                ..TremoloKnobs::default()
            },
        );
        for x in [0.3, -0.7, 1.0] {
            assert_eq!(tremolo.process(x, x), (x, x));
        }
    }

    #[test]
    fn odd_knobs_are_fitted() {
        let knobs = TremoloKnobs {
            rate_hz: f32::INFINITY,
            depth: 7.0,
        }
        .sanitized();
        assert_eq!(knobs.rate_hz, TremoloKnobs::default().rate_hz);
        assert_eq!(knobs.depth, 1.0);
    }
}
