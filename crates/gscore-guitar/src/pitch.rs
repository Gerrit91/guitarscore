//! A pitch shifter block: the sound moved by semitones and cents, blended with the dry one.
//!
//! The shifting is craft-audio-dsp's phase vocoder, which keeps chords and the length of the
//! notes. It hands its sound back one analysis frame late ([`Pitch::latency`], 43 ms at
//! 48 kHz): the mixer holds the other tracks back by as much, and the dry sound waits here,
//! so the two line up. Set to no shift it passes the dry sound, just as late: turning the
//! knob through zero does not move the track in time.

use craft_audio_dsp::AudioEffect;
use craft_audio_dsp::effects::PitchShifter;

/// How long a change of the blend takes, in seconds.
const BLEND_TIME: f32 = 0.01;

/// The knobs of a pitch block.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PitchKnobs {
    /// Whole semitones, -12 to 12.
    pub semitones: f32,
    /// Hundredths of a semitone on top, -50 to 50.
    pub cents: f32,
    /// The share of the shifted sound: 0 dry, 1 only the shifted one.
    pub mix: f32,
}

impl PitchKnobs {
    /// The most semitones either way.
    pub const MAX_SEMITONES: f32 = 12.0;
    /// The most cents either way.
    pub const MAX_CENTS: f32 = 50.0;

    /// Every knob in its range; the default for what is not a number.
    #[must_use]
    pub fn sanitized(self) -> Self {
        let defaults = PitchKnobs::default();
        let keep = |value: f32, most: f32, default: f32| {
            if value.is_finite() {
                value.clamp(-most, most)
            } else {
                default
            }
        };
        PitchKnobs {
            semitones: keep(self.semitones, Self::MAX_SEMITONES, defaults.semitones).round(),
            cents: keep(self.cents, Self::MAX_CENTS, defaults.cents),
            mix: keep(self.mix, 1.0, defaults.mix).max(0.0),
        }
    }

    /// Both together, in semitones, within the most the shifter does.
    fn shift(self) -> f32 {
        (self.semitones + self.cents / 100.0).clamp(-Self::MAX_SEMITONES, Self::MAX_SEMITONES)
    }
}

impl Default for PitchKnobs {
    /// A semitone down, all of it: a guitar in standard tuning sounds in E flat.
    fn default() -> Self {
        PitchKnobs {
            semitones: -1.0,
            cents: 0.0,
            mix: 1.0,
        }
    }
}

/// One side: its shifter, and the dry sound waiting for it.
struct Side {
    shifter: PitchShifter,
    dry: Vec<f32>,
    at: usize,
}

impl Side {
    fn process(&mut self, sample: f32, blend: f32) -> f32 {
        let mut wet = [sample];
        self.shifter.process(&mut [&mut wet]);
        let dry = self.dry.get_mut(self.at).map_or(sample, |slot| {
            let late = *slot;
            *slot = sample;
            late
        });
        self.at = self.at.saturating_add(1);
        if self.at >= self.dry.len() {
            self.at = 0;
        }
        dry + (wet[0] - dry) * blend
    }

    fn reset(&mut self) {
        self.shifter.reset();
        self.dry.fill(0.0);
        self.at = 0;
    }
}

/// The pitch block, left and right (the right only once the signal is stereo).
pub(crate) struct Pitch {
    sides: [Side; 2],
    /// The share of the shifted sound now, and where it goes.
    blend: f32,
    target: f32,
    glide: f32,
}

impl std::fmt::Debug for Pitch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pitch")
            .field("blend", &self.target)
            .finish_non_exhaustive()
    }
}

impl Pitch {
    /// Allocates all it needs.
    pub(crate) fn new(sample_rate: f32, knobs: PitchKnobs) -> Self {
        let mut pitch = Pitch {
            sides: [(); 2].map(|()| {
                let shifter = PitchShifter::new(sample_rate, 1);
                Side {
                    dry: vec![0.0; shifter.latency()],
                    shifter,
                    at: 0,
                }
            }),
            blend: 0.0,
            target: 0.0,
            glide: 1.0 - (-1.0 / (BLEND_TIME * sample_rate.max(1.0))).exp(),
        };
        pitch.set_knobs(knobs);
        pitch.reset();
        pitch
    }

    /// Takes new knob values; the pitch and the blend glide there. No allocation.
    pub(crate) fn set_knobs(&mut self, knobs: PitchKnobs) {
        let knobs = knobs.sanitized();
        let shift = knobs.shift();
        for side in &mut self.sides {
            let _ = side.shifter.set_param("semitones", shift);
        }
        // Without a shift the dry sound is the exact one.
        self.target = if shift.abs() < 1e-3 { 0.0 } else { knobs.mix };
    }

    /// How many frames late the sound comes out.
    pub(crate) fn latency(&self) -> u32 {
        let [left, _] = &self.sides;
        u32::try_from(left.shifter.latency()).unwrap_or(u32::MAX)
    }

    /// One sample of both sides; a mono signal (`stereo` false) runs once.
    pub(crate) fn process(&mut self, left: f32, right: f32, stereo: bool) -> (f32, f32) {
        self.blend += (self.target - self.blend) * self.glide;
        let [on_left, on_right] = &mut self.sides;
        let left = on_left.process(left, self.blend);
        let right = if stereo {
            on_right.process(right, self.blend)
        } else {
            left
        };
        (left, right)
    }

    /// Silence, and the knobs where they were set.
    pub(crate) fn reset(&mut self) {
        for side in &mut self.sides {
            side.reset();
        }
        self.blend = self.target;
    }
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::indexing_slicing,
        clippy::arithmetic_side_effects
    )]

    use super::*;

    const RATE: f32 = 48_000.0;

    /// Sine and cosine of a tone at a frame, worked out finely enough for a long one.
    fn turn(hz: f32, at: usize) -> (f32, f32) {
        let turns = f64::from(hz) * at as f64 / f64::from(RATE);
        let (sin, cos) = (std::f64::consts::TAU * turns.fract()).sin_cos();
        (sin as f32, cos as f32)
    }

    fn sine(hz: f32, frames: usize) -> Vec<f32> {
        (0..frames).map(|at| 0.5 * turn(hz, at).0).collect()
    }

    fn run(pitch: &mut Pitch, input: &[f32]) -> Vec<f32> {
        input
            .iter()
            .map(|sample| pitch.process(*sample, *sample, false).0)
            .collect()
    }

    /// How loud `hz` is in `sound`.
    fn tone(sound: &[f32], hz: f32) -> f32 {
        let (mut re, mut im) = (0.0_f32, 0.0_f32);
        for (at, sample) in sound.iter().enumerate() {
            let (sin, cos) = turn(hz, at);
            re += sample * cos;
            im += sample * sin;
        }
        2.0 * re.hypot(im) / sound.len() as f32
    }

    fn knobs(semitones: f32, cents: f32, mix: f32) -> PitchKnobs {
        PitchKnobs {
            semitones,
            cents,
            mix,
        }
    }

    #[test]
    fn it_moves_a_note_by_semitones_and_cents() {
        for (semitones, cents) in [(-1.0, 0.0), (2.0, 50.0), (-12.0, 0.0), (0.0, 30.0)] {
            let mut pitch = Pitch::new(RATE, knobs(semitones, cents, 1.0));
            let out = run(&mut pitch, &sine(330.0, 48_000));
            let tail = &out[24_000..];
            let hz = 330.0 * 2.0_f32.powf((semitones + cents / 100.0) / 12.0);
            let level = tone(tail, hz);
            assert!((level - 0.5).abs() < 0.08, "{semitones} {cents}: {level}");
        }
    }

    #[test]
    fn without_a_shift_it_only_delays() {
        let mut pitch = Pitch::new(RATE, knobs(0.0, 0.0, 1.0));
        let input = sine(330.0, 9_000);
        let out = run(&mut pitch, &input);
        let late = pitch.latency() as usize;
        assert_eq!(out[late..], input[..9_000 - late]);
        assert!(out[..late].iter().all(|sample| *sample == 0.0));
    }

    #[test]
    fn the_dry_share_is_in_time_with_the_shifted_one() {
        // An octave up at half: both notes sound, and the dry one starts when it should.
        let mut pitch = Pitch::new(RATE, knobs(12.0, 0.0, 0.5));
        let out = run(&mut pitch, &sine(330.0, 48_000));
        let tail = &out[24_000..];
        assert!((tone(tail, 330.0) - 0.25).abs() < 0.04);
        assert!((tone(tail, 660.0) - 0.25).abs() < 0.05);
        // Turned to no shift while it plays, no jump in the sound.
        let mut pitch = Pitch::new(RATE, knobs(-2.0, 0.0, 1.0));
        let input = sine(220.0, 30_000);
        let mut out = run(&mut pitch, &input[..15_000]);
        pitch.set_knobs(knobs(0.0, 0.0, 1.0));
        out.extend(run(&mut pitch, &input[15_000..]));
        let step = out[4_000..]
            .windows(2)
            .map(|pair| (pair[1] - pair[0]).abs())
            .fold(0.0, f32::max);
        assert!(step < 0.04, "{step}");
    }

    #[test]
    fn wild_knobs_are_kept_in_range() {
        let kept = knobs(99.0, f32::NAN, -3.0).sanitized();
        assert_eq!(kept, knobs(12.0, 0.0, 0.0));
        assert_eq!(knobs(12.0, 50.0, 1.0).shift(), 12.0);
    }
}
