//! A pitch shifter block: the sound moved by semitones and cents, blended with the dry one.
//!
//! There are two ways to shift. The smooth one is craft-audio-dsp's phase vocoder. It hands its sound back one analysis frame late ([`Pitch::latency`], 43 ms at
//! 48 kHz): the mixer holds the other tracks back by as much, and the dry sound waits here,
//! so the two line up. Set to no shift it passes the dry sound, just as late: turning the
//! knob through zero does not move the track in time.
//!
//! The other ([`PitchKnobs::live`]) is for playing through: some 8 ms late on a guitar
//! ([`LiveShift`]).

use craft_audio_dsp::AudioEffect;
use craft_audio_dsp::effects::PitchShifter;

use crate::live_shift::{LOWEST, LiveShift};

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
    /// The quick way of shifting, to play through; else the smooth one.
    pub live: bool,
    /// The lowest note that reaches the block, in Hz (0: not known): the quick way is as late
    /// as it takes. No knob: the track's tuning says it ([`crate::ChainKnobs::tuned`]).
    pub lowest: f32,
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
            live: self.live,
            lowest: if self.lowest.is_finite() && self.lowest > 0.0 {
                self.lowest
            } else {
                0.0
            },
        }
    }

    /// Both together, in semitones, within the most the shifter does.
    pub(crate) fn shift(self) -> f32 {
        (self.semitones + self.cents / 100.0).clamp(-Self::MAX_SEMITONES, Self::MAX_SEMITONES)
    }
}

impl Default for PitchKnobs {
    /// No shift yet; once turned, all of the sound is shifted.
    fn default() -> Self {
        PitchKnobs {
            semitones: 0.0,
            cents: 0.0,
            mix: 1.0,
            live: false,
            lowest: 0.0,
        }
    }
}

/// The dry sound waiting for the shifted one, on both sides.
struct Wait {
    line: Vec<[f32; 2]>,
    at: usize,
}

impl Wait {
    /// Takes a frame and gives the one `late` frames before it.
    fn process(&mut self, input: [f32; 2], late: usize) -> [f32; 2] {
        let length = self.line.len();
        if let Some(slot) = self.line.get_mut(self.at) {
            *slot = input;
        }
        let from = self.at.saturating_add(length).saturating_sub(late);
        let from = from.checked_rem(length).unwrap_or(0);
        self.at = self.at.saturating_add(1);
        if self.at >= length {
            self.at = 0;
        }
        self.line.get(from).copied().unwrap_or(input)
    }
}

/// The pitch block, left and right.
pub(crate) struct Pitch {
    /// The smooth shifters (the right one runs only once the signal is stereo).
    smooth: [PitchShifter; 2],
    quick: LiveShift,
    /// Which of them plays, and which should: the sound fades out and in between.
    live: bool,
    wanted: bool,
    level: f32,
    /// Nothing was played yet: knobs count at once.
    fresh: bool,
    /// Frames until the one just chosen has filled up and may be heard.
    filling: usize,
    dry: Wait,
    /// The share of the shifted sound now, and where it goes.
    blend: f32,
    target: f32,
    glide: f32,
}

impl std::fmt::Debug for Pitch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pitch")
            .field("blend", &self.target)
            .field("live", &self.wanted)
            .finish_non_exhaustive()
    }
}

impl Pitch {
    /// Allocates all it needs, for both ways of shifting.
    pub(crate) fn new(sample_rate: f32, knobs: PitchKnobs) -> Self {
        let smooth = [(); 2].map(|()| PitchShifter::new(sample_rate, 1));
        let [left, _] = &smooth;
        let quick = LiveShift::new(sample_rate);
        let longest = left.latency().max(quick.latency());
        let mut pitch = Pitch {
            dry: Wait {
                line: vec![[0.0; 2]; longest.saturating_add(1)],
                at: 0,
            },
            smooth,
            quick,
            live: knobs.live,
            wanted: knobs.live,
            level: 1.0,
            fresh: true,
            filling: 0,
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
        for side in &mut self.smooth {
            let _ = side.set_param("semitones", shift);
        }
        self.quick.set_semitones(shift);
        self.quick.set_lowest(if knobs.lowest > 0.0 {
            knobs.lowest
        } else {
            LOWEST
        });
        self.wanted = knobs.live;
        // Without a shift the dry sound is the exact one.
        self.target = if shift.abs() < 1e-3 { 0.0 } else { knobs.mix };
        if self.fresh {
            self.live = self.wanted;
            self.blend = self.target;
        }
    }

    /// How many frames late the sound comes out.
    pub(crate) fn latency(&self) -> u32 {
        u32::try_from(self.late(self.wanted)).unwrap_or(u32::MAX)
    }

    fn late(&self, live: bool) -> usize {
        let [left, _] = &self.smooth;
        if live {
            self.quick.latency()
        } else {
            left.latency()
        }
    }

    /// One sample of both sides; a mono signal (`stereo` false) runs once.
    pub(crate) fn process(&mut self, left: f32, right: f32, stereo: bool) -> (f32, f32) {
        self.fresh = false;
        self.blend += (self.target - self.blend) * self.glide;
        if self.live != self.wanted {
            self.level -= 0.5 * self.glide;
            if self.level <= 0.0 {
                self.live = self.wanted;
                self.empty();
                self.level = 0.0;
                self.filling = self.late(self.live).saturating_mul(2);
            }
        } else if self.filling > 0 {
            self.filling = self.filling.saturating_sub(1);
        } else if self.level < 1.0 {
            self.level = (self.level + 0.5 * self.glide).min(1.0);
        }
        let input = [left, if stereo { right } else { left }];
        let wet = if self.live {
            self.quick.process(input)
        } else {
            let [on_left, on_right] = &mut self.smooth;
            let mut wet = [left];
            on_left.process(&mut [&mut wet]);
            let [out_left] = wet;
            if stereo {
                let mut wet = [right];
                on_right.process(&mut [&mut wet]);
                let [out_right] = wet;
                [out_left, out_right]
            } else {
                [out_left; 2]
            }
        };
        let dry = self.dry.process(input, self.late(self.live));
        let mix = |dry: f32, wet: f32| (dry + (wet - dry) * self.blend) * self.level;
        let ([dry_left, dry_right], [wet_left, wet_right]) = (dry, wet);
        (mix(dry_left, wet_left), mix(dry_right, wet_right))
    }

    /// Silence in the shifters.
    fn empty(&mut self) {
        for side in &mut self.smooth {
            side.reset();
        }
        self.quick.reset();
    }

    /// Silence, and the knobs where they were set.
    pub(crate) fn reset(&mut self) {
        self.empty();
        self.dry.line.fill([0.0; 2]);
        self.dry.at = 0;
        self.live = self.wanted;
        self.level = 1.0;
        self.fresh = true;
        self.filling = 0;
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
            ..PitchKnobs::default()
        }
    }

    fn live(semitones: f32, mix: f32) -> PitchKnobs {
        PitchKnobs {
            live: true,
            ..knobs(semitones, 0.0, mix)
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

    #[test]
    fn the_live_way_moves_notes_at_every_rate() {
        // From a low B to the high E string's twelfth fret.
        for semitones in [-12.0, -2.0, -1.0, 3.0, 12.0] {
            for hz in [61.7, 110.0, 330.0, 659.0] {
                let mut pitch = Pitch::new(RATE, live(semitones, 1.0));
                let out = run(&mut pitch, &sine(hz, 48_000));
                let level = tone(&out[24_000..], hz * (semitones / 12.0_f32).exp2());
                assert!((level - 0.5).abs() < 0.06, "{hz} by {semitones}: {level}");
            }
        }
        // At 96 kHz the same frames are half as high.
        let mut pitch = Pitch::new(2.0 * RATE, live(-2.0, 1.0));
        let out = run(&mut pitch, &sine(110.0, 96_000));
        let level = tone(&out[48_000..], 110.0 * (-2.0_f32 / 12.0).exp2());
        assert!((level - 0.5).abs() < 0.06, "{level}");
    }

    #[test]
    fn the_live_way_is_quick_and_a_stroke_comes_at_once() {
        for semitones in [-2.0, 2.0] {
            let mut pitch = Pitch::new(RATE, live(semitones, 1.0));
            assert_eq!(pitch.latency(), 497);
            // Strokes at many places of the drift: none waits longer than the span.
            for round in 0..20_usize {
                let _ = run(&mut pitch, &vec![0.0; 7_000 + 137 * round]);
                let out = run(&mut pitch, &sine(220.0, 4_000));
                let start = out.iter().position(|sample| sample.abs() > 0.05).unwrap();
                assert!(start < 1_000, "{semitones}: {start}");
            }
        }
    }

    #[test]
    fn stereo_stays_where_it_is() {
        let mut pitch = Pitch::new(RATE, live(-2.0, 1.0));
        for sample in sine(196.0, 20_000) {
            let (left, right) = pitch.process(sample, 0.5 * sample, true);
            assert!((right - 0.5 * left).abs() < 1e-4);
        }
    }

    #[test]
    fn changing_the_way_does_not_click() {
        let mut pitch = Pitch::new(RATE, knobs(-2.0, 0.0, 1.0));
        let input = sine(220.0, 60_000);
        let mut out = run(&mut pitch, &input[..20_000]);
        pitch.set_knobs(live(-2.0, 1.0));
        assert_eq!(pitch.latency(), 497);
        out.extend(run(&mut pitch, &input[20_000..40_000]));
        pitch.set_knobs(knobs(-2.0, 0.0, 1.0));
        out.extend(run(&mut pitch, &input[40_000..]));
        let step = out[6_000..]
            .windows(2)
            .map(|pair| (pair[1] - pair[0]).abs())
            .fold(0.0, f32::max);
        assert!(step < 0.03, "{step}");
        assert!(tone(&out[30_000..40_000], 196.0) > 0.4, "it plays again");
    }
}

#[cfg(test)]
mod strokes {
    #![allow(
        clippy::unwrap_used,
        clippy::indexing_slicing,
        clippy::arithmetic_side_effects
    )]
    use super::*;
    use crate::{Attack, GuitarModel, Pluck, StringVoice, frequency};

    /// Plucks every `gap` frames over a low E that rings on; the sound and the strokes.
    fn played(gap: usize, palm_mute: bool) -> (Vec<f32>, Vec<usize>) {
        let model = GuitarModel::Electric.strings();
        let mut low = StringVoice::new(48_000.0, 20.0, model);
        let mut high = StringVoice::new(48_000.0, 20.0, model);
        let pluck = |key: u8, palm_mute: bool| Pluck {
            frequency: frequency(key, 0.0),
            velocity: 0.7,
            attack: Attack::Pick,
            palm_mute,
            dead: false,
            harmonic: false,
        };
        low.pluck(pluck(40, false));
        let (mut out, mut strokes) = (Vec::new(), Vec::new());
        for step in 0..60_u8 {
            if step > 3 {
                strokes.push(out.len());
            }
            high.pluck(pluck(45 + step % 4 * 3, palm_mute));
            let start = out.len();
            out.resize(start + gap, 0.0);
            low.render(&mut out[start..]);
            high.render(&mut out[start..]);
        }
        (out, strokes)
    }

    /// How sharp the sound is: a smoothed second difference.
    fn edge(sound: &[f32]) -> Vec<f32> {
        let mut level = 0.0;
        let mut out = vec![0.0; 2];
        out.extend(sound.windows(3).map(|x| {
            level += ((x[2] - 2.0 * x[1] + x[0]).abs() - level) * 0.05;
            level
        }));
        out
    }

    /// How many frames after `stroke` the attack has come up: over what rang before it, half
    /// of the way to its sharpest.
    fn arrives(edges: &[f32], stroke: usize) -> usize {
        let most = |part: &[f32]| part.iter().copied().fold(0.0, f32::max);
        let before = most(&edges[stroke - 700..stroke]);
        let after = &edges[stroke..stroke + 1_400];
        let half = before + 0.5 * (most(after) - before);
        after.iter().position(|edge| *edge >= half).unwrap()
    }

    #[test]
    fn a_stroke_comes_quickly_over_ringing_notes() {
        for (gap, palm_mute) in [(12_000, false), (6_000, false), (4_000, true)] {
            let (input, strokes) = played(gap, palm_mute);
            for semitones in [-2.0, -1.0, 2.0] {
                let knobs = PitchKnobs {
                    semitones,
                    live: true,
                    lowest: 82.4,
                    ..PitchKnobs::default()
                };
                let mut pitch = Pitch::new(48_000.0, knobs);
                let output: Vec<f32> = input
                    .iter()
                    .map(|sample| pitch.process(*sample, *sample, false).0)
                    .collect();
                let (input, output) = (edge(&input), edge(&output));
                let mut late: Vec<usize> = strokes[..strokes.len() - 1]
                    .iter()
                    .map(|at| arrives(&output, *at).saturating_sub(arrives(&input, *at)))
                    .collect();
                late.sort_unstable();
                // Nine of ten within 5 ms, all within 12.
                let most = late[late.len() * 9 / 10];
                assert!(most <= 240, "{gap} by {semitones}: {most}");
                assert!(
                    late[late.len() - 1] <= 576,
                    "{gap} by {semitones}: {late:?}"
                );
            }
        }
    }

    #[test]
    fn the_tuning_says_how_late_it_is() {
        let late = |lowest: f32| {
            let knobs = PitchKnobs {
                live: true,
                lowest,
                ..PitchKnobs::default()
            };
            Pitch::new(48_000.0, knobs).latency()
        };
        // E standard, a low B or nothing known, a bass.
        assert_eq!((late(82.4), late(61.7), late(0.0)), (384, 497, 497));
        assert_eq!(late(41.2), 720);
    }

    #[test]
    fn a_bass_stays_clean() {
        let knobs = PitchKnobs {
            semitones: -2.0,
            live: true,
            lowest: 41.2,
            ..PitchKnobs::default()
        };
        let mut pitch = Pitch::new(48_000.0, knobs);
        let turn = |hz: f32, at: usize| {
            (std::f32::consts::TAU * (hz * at as f32 / 48_000.0).fract()).sin_cos()
        };
        let out: Vec<f32> = (0..48_000)
            .map(|at| {
                let sample = 0.5 * turn(41.2, at).0;
                pitch.process(sample, sample, false).0
            })
            .collect();
        let hz = 41.2 * (-2.0_f32 / 12.0).exp2();
        let (mut re, mut im) = (0.0_f32, 0.0_f32);
        for (at, sample) in out.iter().enumerate().skip(24_000) {
            let (sin, cos) = turn(hz, at);
            re += sample * cos;
            im += sample * sin;
        }
        let level = re.hypot(im) / 12_000.0;
        assert!((level - 0.5).abs() < 0.04, "{level}");
    }
}
