//! A noise gate: it lets the guitar through while it plays and closes in the pauses, so an
//! amp's hiss and a drive's hum do not fill them. Both sides share one gain (linked), so the
//! stereo picture stays put.
//!
//! An envelope follows the louder side's peak; the gate opens above the threshold, stays
//! open for a short hold, and closes again a few dB lower (hysteresis, so a note dying
//! around the threshold does not chatter), the gain falling over the release time.

/// The knobs of a gate block.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GateKnobs {
    /// Where the gate opens, dBFS.
    pub threshold_db: f32,
    /// How long the gain takes to fall once the gate closes, ms.
    pub release_ms: f32,
}

impl Default for GateKnobs {
    fn default() -> Self {
        GateKnobs {
            threshold_db: -60.0,
            release_ms: 60.0,
        }
    }
}

impl GateKnobs {
    /// Every value in its range (a hand-edited settings file can hold anything).
    pub fn sanitized(self) -> Self {
        let default = GateKnobs::default();
        GateKnobs {
            threshold_db: crate::knobs::fit(
                self.threshold_db,
                crate::knob_ranges::GATE_THRESHOLD,
                default.threshold_db,
            ),
            release_ms: crate::knobs::fit(
                self.release_ms,
                crate::knob_ranges::GATE_RELEASE,
                default.release_ms,
            ),
        }
    }
}

/// How long the gate stays open after the level falls, seconds.
const HOLD_SECONDS: f32 = 0.015;
/// How fast the gain rises when the gate opens, seconds (fast, but not a click).
const ATTACK_SECONDS: f32 = 0.0003;
/// How fast the envelope lets go of a peak, seconds.
const ENVELOPE_SECONDS: f32 = 0.005;
/// How far below the threshold the gate closes again (about -4.4 dB).
const CLOSE_RATIO: f32 = 0.6;
/// Below this gain (-80 dB) a closing gate is shut: the exponential never gets there.
const SHUT: f32 = 1e-4;

/// The gate of one chain block.
#[derive(Debug, Clone)]
pub(crate) struct Gate {
    rate: f32,
    open_level: f32,
    close_level: f32,
    hold_samples: u32,
    envelope_fall: f32,
    attack: f32,
    release: f32,
    envelope: f32,
    gain: f32,
    open: bool,
    held: u32,
}

impl Gate {
    /// A gate for `sample_rate` with `knobs`.
    pub(crate) fn new(sample_rate: f32, knobs: GateKnobs) -> Self {
        let rate = sample_rate.max(1.0);
        let mut gate = Gate {
            rate,
            open_level: 0.0,
            close_level: 0.0,
            hold_samples: (HOLD_SECONDS * rate) as u32,
            envelope_fall: coefficient(ENVELOPE_SECONDS, rate),
            attack: 1.0 - coefficient(ATTACK_SECONDS, rate),
            release: 0.0,
            envelope: 0.0,
            gain: 1.0,
            open: true,
            held: 0,
        };
        gate.set_knobs(knobs);
        gate
    }

    /// New knob values, keeping what it is doing (no allocation).
    pub(crate) fn set_knobs(&mut self, knobs: GateKnobs) {
        let knobs = knobs.sanitized();
        self.open_level = 10.0_f32.powf(knobs.threshold_db / 20.0);
        self.close_level = self.open_level * CLOSE_RATIO;
        self.release = 1.0 - coefficient(knobs.release_ms / 1_000.0, self.rate);
    }

    /// Open, as before anything was played.
    pub(crate) fn reset(&mut self) {
        self.envelope = 0.0;
        self.gain = 1.0;
        self.open = true;
        self.held = 0;
    }

    /// One frame through the gate (both sides, one gain).
    pub(crate) fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        let level = left.abs().max(right.abs());
        self.envelope = if level > self.envelope {
            level
        } else {
            self.envelope * self.envelope_fall
        };
        if self.envelope >= self.open_level {
            self.open = true;
            self.held = self.hold_samples;
        } else if self.envelope < self.close_level {
            if self.held > 0 {
                self.held = self.held.saturating_sub(1);
            } else {
                self.open = false;
            }
        }
        let target = if self.open { 1.0 } else { 0.0 };
        let speed = if target > self.gain {
            self.attack
        } else {
            self.release
        };
        self.gain += (target - self.gain) * speed;
        if !self.open && self.gain < SHUT {
            self.gain = 0.0;
        }
        (left * self.gain, right * self.gain)
    }
}

/// The per-sample factor of an exponential that falls to 1/e in `seconds`.
pub(crate) fn coefficient(seconds: f32, rate: f32) -> f32 {
    let samples = (seconds * rate).max(1.0);
    (-1.0 / samples).exp()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::indexing_slicing, clippy::arithmetic_side_effects)]

    use std::f32::consts::TAU;

    use super::*;

    const RATE: f32 = 48_000.0;

    fn peak(samples: &[f32]) -> f32 {
        samples.iter().fold(0.0, |peak, x| peak.max(x.abs()))
    }

    #[test]
    fn a_note_passes_and_the_hiss_after_it_is_shut_out() {
        let mut gate = Gate::new(RATE, GateKnobs::default());
        // Half a second of a note at -12 dB, then hiss at -70 dB (below the -60 dB threshold).
        let note: Vec<f32> = (0..24_000)
            .map(|i| 0.25 * (TAU * 220.0 * i as f32 / RATE).sin())
            .collect();
        let hiss: Vec<f32> = (0..48_000)
            .map(|i| 0.000_3 * (TAU * 3_000.0 * i as f32 / RATE).sin())
            .collect();
        let played: Vec<f32> = note.iter().map(|&x| gate.process(x, x).0).collect();
        assert!(
            (peak(&played[12_000..]) - 0.25).abs() < 0.01,
            "the note goes through"
        );
        let after: Vec<f32> = hiss.iter().map(|&x| gate.process(x, x).0).collect();
        // Shut (-80 dB and below is silence) once the release has run its course.
        assert!(peak(&after[36_000..]) == 0.0, "the hiss is shut out");
        assert!(peak(&after[2_400..4_800]) > 0.0, "but not at once");
    }

    #[test]
    fn the_gain_falls_over_the_release_time() {
        let mut gate = Gate::new(
            RATE,
            GateKnobs {
                release_ms: 100.0,
                ..GateKnobs::default()
            },
        );
        for _ in 0..4_800 {
            let _ = gate.process(0.5, 0.5);
        }
        // Quiet from here: the envelope lets go of the note, the hold runs out, then the
        // gain falls to 1/e in the 100 ms release.
        let mut gains = Vec::new();
        for _ in 0..24_000 {
            let (out, _) = gate.process(0.000_01, 0.000_01);
            gains.push(out / 0.000_01);
        }
        assert!(gains[480] > 0.99, "held open at first");
        let closing = gains
            .iter()
            .position(|&gain| gain < 0.999)
            .expect("the gate closes");
        assert!(
            closing > (0.015 * RATE) as usize,
            "not before the hold ran out"
        );
        let after_release = gains[closing + (0.1 * RATE) as usize];
        assert!(
            (0.3..0.42).contains(&after_release),
            "about 1/e after the release time: {after_release}"
        );
    }

    #[test]
    fn nothing_odd_comes_out() {
        let mut gate = Gate::new(
            RATE,
            GateKnobs {
                threshold_db: f32::NAN,
                release_ms: -5.0,
            },
        );
        for x in [0.0, 1.0, -1.0, 1e-9] {
            let (l, r) = gate.process(x, -x);
            assert!(l.is_finite() && r.is_finite());
        }
    }
}
