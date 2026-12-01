//! A guitar or bass amp, computed: a preamp of up to three clipping stages and a tone stack
//! (the amp kinds and their channels are [`AmpKind`] and [`AmpVoice`]). It
//! plays direct, as an amp's line out would: a Cab block after it is its speaker. Nothing is captured from a real amp; the stages are what makes a tube preamp
//! sound the way it does, simplified:
//!
//! ```text
//!  in ─► tight ─► voice ─► drive ─┬─[ 4× oversampled ]────────────────────────┬─► tone ─► level
//!        (low cut) (mid push)     └► stage ─► couple ─► stage ─► … ─► smooth ─┘   stack
//! ```
//!
//! - **Tight** takes the lows out before the clipping, so palm mutes stay a chug instead
//!   of a fart; a higher-gain voice cuts higher.
//! - **Stages** clip softly and a little lopsided (a tube's bias), which adds the even
//!   harmonics that make a tube sound warm. Between them a coupling capacitor (a low cut)
//!   and the plate's roll-off (a high cut); the Gain knob sits before the first.
//! - **4× oversampling** runs the stages four times as fast, so the harmonics the clipping
//!   makes above half the sample rate are filtered away instead of folding back down as
//!   the harsh, inharmonic fizz cheap distortion has.
//! - **Tone stack** after the preamp, as on most amps: Bass, Mid and Treble shelves and a
//!   bell, each ±12 dB.

use crate::filters::{Biquad, DcBlocker};
use crate::oversample::{FACTOR as OVERSAMPLE, Oversampler};

/// At most this many clipping stages.
const STAGES: usize = 3;
/// The strings' level into the stages. A chord picked hard on the electric's bridge
/// humbucker sustains at about 0.035 RMS after the Tight cut (its attack peaks near 1.2).
/// At this pad a clean voice at half gain barely touches such a chord, a crunch at half
/// gain crunches (its peaks stand about twice its body, against seven times dry) and a
/// lead saturates. Until 2026-11-11 it was 0.15, calibrated on a mis-summed test chord
/// about 25 dB hotter than real strings: the clean and crunch voices played far too
/// clean, and the lead had 10 dB less gain than now.
pub(crate) const INPUT_PAD: f32 = 0.5;

/// The amp kinds: a guitar amp with one to three channels, or a bass amp with one.
/// None is a capture of a real amp; each is a type of amp, made of the stages below.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AmpKind {
    /// A modern three-channel high-gain head: a clean channel, a crunch and a tight,
    /// saturated lead.
    #[default]
    ModernHighGain,
    /// A classic British head with one channel: open, mid-forward, from edge of breakup
    /// to a rock lead.
    BritishClassic,
    /// An American clean combo with one channel: bright, scooped and clean far up.
    AmericanClean,
    /// A solid-state bass head: the whole low end, clean at low gain, a growl turned up.
    SolidStateBass,
    /// A tube bass head: warmer and rounder, it breaks up earlier into a thick growl.
    TubeBass,
}

impl AmpKind {
    /// The guitar amps, in the order a user interface shows them.
    pub const GUITAR: [AmpKind; 3] = [
        AmpKind::ModernHighGain,
        AmpKind::BritishClassic,
        AmpKind::AmericanClean,
    ];
    /// The bass amps, in the order a user interface shows them.
    pub const BASS: [AmpKind; 2] = [AmpKind::SolidStateBass, AmpKind::TubeBass];

    /// Its name.
    pub fn label(self) -> &'static str {
        match self {
            AmpKind::ModernHighGain => "Modern High Gain",
            AmpKind::BritishClassic => "British Classic",
            AmpKind::AmericanClean => "American Clean",
            AmpKind::SolidStateBass => "Solid-State Bass",
            AmpKind::TubeBass => "Tube Bass",
        }
    }

    /// Whether it is a bass amp.
    pub fn is_bass(self) -> bool {
        matches!(self, AmpKind::SolidStateBass | AmpKind::TubeBass)
    }

    /// Its channels (one for most amps), the first the one it starts on.
    pub fn channels(self) -> &'static [AmpVoice] {
        match self {
            AmpKind::ModernHighGain => &[AmpVoice::Clean, AmpVoice::Crunch, AmpVoice::Lead],
            AmpKind::BritishClassic => &[AmpVoice::British],
            AmpKind::AmericanClean => &[AmpVoice::American],
            AmpKind::SolidStateBass => &[AmpVoice::Bass],
            AmpKind::TubeBass => &[AmpVoice::TubeBass],
        }
    }
}

/// One channel of an amp kind (see [`AmpKind`]): how many stages clip, how hard, how
/// tight, and how its tone stack is voiced.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AmpVoice {
    /// The high-gain head's clean channel. One stage, little gain: clean until picked
    /// hard, then it breaks up a bit.
    Clean,
    /// The high-gain head's crunch channel. Two stages: a pushed, crunchy rhythm.
    #[default]
    Crunch,
    /// The high-gain head's lead channel. Three stages, a mid push before them and a
    /// tight low end: high-gain lead and rhythm.
    Lead,
    /// The solid-state bass head: one stage that keeps the whole low end (no tight cut to
    /// speak of), a little push at the low punch, and a wide gain range from clean to
    /// growl.
    Bass,
    /// The British head: two stages, an upper-mid push, a looser low end than the lead.
    British,
    /// The American combo: one stage that stays clean long, bright, its mids scooped.
    American,
    /// The tube bass head: two warm, lopsided stages that keep the lows and growl early,
    /// its treble softer.
    TubeBass,
}

impl AmpVoice {
    /// Every channel of every amp kind.
    pub const ALL: [AmpVoice; 7] = [
        AmpVoice::Clean,
        AmpVoice::Crunch,
        AmpVoice::Lead,
        AmpVoice::Bass,
        AmpVoice::British,
        AmpVoice::American,
        AmpVoice::TubeBass,
    ];

    /// The amp kind it is a channel of.
    pub fn kind(self) -> AmpKind {
        match self {
            AmpVoice::Clean | AmpVoice::Crunch | AmpVoice::Lead => AmpKind::ModernHighGain,
            AmpVoice::Bass => AmpKind::SolidStateBass,
            AmpVoice::British => AmpKind::BritishClassic,
            AmpVoice::American => AmpKind::AmericanClean,
            AmpVoice::TubeBass => AmpKind::TubeBass,
        }
    }

    /// Its name: the channel's on an amp with several, else the amp's.
    pub fn label(self) -> &'static str {
        match self {
            AmpVoice::Clean => "Clean",
            AmpVoice::Crunch => "Crunch",
            AmpVoice::Lead => "Lead",
            AmpVoice::Bass | AmpVoice::British | AmpVoice::American | AmpVoice::TubeBass => {
                self.kind().label()
            }
        }
    }

    fn shape(self) -> VoiceShape {
        match self {
            AmpVoice::Clean => VoiceShape {
                tight: 40.0,
                push: (800.0, 0.0),
                drive_db: (0.0, 20.0),
                stage_gain: [1.0, 1.0, 1.0],
                stages: 1,
                bias: 0.05,
                plate: 9_000.0,
                // The pad given back (exactly, so clean is unity at no gain), less as the
                // gain rises (it clips by then).
                trim_db: 6.0,
                trim_follow: 0.7,
                stack: NEUTRAL_STACK,
            },
            AmpVoice::Crunch => VoiceShape {
                tight: 90.0,
                push: (900.0, 4.0),
                drive_db: (6.0, 34.0),
                stage_gain: [1.0, 5.0, 1.0],
                stages: 2,
                bias: 0.15,
                plate: 7_000.0,
                trim_db: -8.4,
                trim_follow: 0.0,
                stack: NEUTRAL_STACK,
            },
            AmpVoice::Lead => VoiceShape {
                // 160 Hz until 2026-11-22: it left a palm-muted low E (most of it its 82 Hz
                // fundamental) little to drive, so chugs came out 6-7 dB short at 60-100 Hz
                // against the owner's Quad Cortex on the same DI, while chords matched. At
                // 90 Hz both do.
                tight: 90.0,
                push: (750.0, 7.0),
                drive_db: (14.0, 46.0),
                stage_gain: [1.0, 6.0, 4.0],
                stages: 3,
                bias: 0.2,
                plate: 6_000.0,
                trim_db: -3.6,
                trim_follow: 0.0,
                stack: NEUTRAL_STACK,
            },
            // Calibrated on the owner's Quad Cortex bass preset (G800K, 2026-11-28): its
            // preamp stays clean up to about -20 dBFS peak in and then holds its output,
            // and the bass strings come in about 5 dB hotter than the owner's DI. At half
            // gain (15 dB) this voice starts to clip near -15 dBFS from the strings: hard
            // notes just touch it, as on the Quad Cortex; more gain growls.
            AmpVoice::Bass => VoiceShape {
                tight: 25.0,
                push: (90.0, 3.0),
                drive_db: (0.0, 30.0),
                stage_gain: [1.0, 1.0, 1.0],
                stages: 1,
                bias: 0.08,
                plate: 10_000.0,
                // The pad given back, and the drive taken off as it rises (most of it: a
                // bass amp turned up is fuller and growls, not much louder).
                trim_db: 6.0,
                trim_follow: 0.8,
                stack: NEUTRAL_STACK,
            },
            AmpVoice::British => VoiceShape {
                tight: 70.0,
                push: (1_300.0, 5.0),
                drive_db: (4.0, 38.0),
                stage_gain: [1.0, 4.0, 1.0],
                stages: 2,
                bias: 0.12,
                plate: 6_500.0,
                trim_db: BRITISH_TRIM_DB,
                trim_follow: 0.0,
                stack: Stack {
                    mid_hz: 900.0,
                    mid_db: 2.0,
                    bright_db: 0.0,
                },
            },
            AmpVoice::American => VoiceShape {
                tight: 50.0,
                push: (2_500.0, 2.0),
                drive_db: (0.0, 24.0),
                stage_gain: [1.0, 1.0, 1.0],
                stages: 1,
                bias: 0.03,
                plate: 11_000.0,
                // The pad given back, and the scoop's loss on a string (about 2 dB).
                trim_db: 8.0,
                trim_follow: 0.75,
                stack: Stack {
                    mid_hz: 450.0,
                    mid_db: -5.0,
                    bright_db: 2.0,
                },
            },
            AmpVoice::TubeBass => VoiceShape {
                tight: 25.0,
                push: (50.0, 3.0),
                drive_db: (0.0, 28.0),
                stage_gain: [1.0, 2.5, 1.0],
                stages: 2,
                bias: 0.2,
                plate: 6_000.0,
                trim_db: TUBE_BASS_TRIM_DB,
                trim_follow: 0.7,
                stack: Stack {
                    mid_hz: 500.0,
                    mid_db: 1.5,
                    bright_db: -2.0,
                },
            },
        }
    }
}

/// What a voice is made of.
#[derive(Debug, Clone, Copy)]
struct VoiceShape {
    /// The low cut before the stages, Hz.
    tight: f32,
    /// A bell before the stages (Hz, dB): what they clip hardest.
    push: (f32, f32),
    /// The Gain knob's range, 0 to 1, in dB before the first stage.
    drive_db: (f32, f32),
    /// The gain before each stage after the first (the first takes the drive).
    stage_gain: [f32; STAGES],
    stages: usize,
    /// How lopsided the stages clip.
    bias: f32,
    /// The plate's high cut between the stages, Hz.
    plate: f32,
    /// The output's trim. Clean gives the pad back exactly (as loud as the strings without
    /// an amp); a crunch and a lead at half gain are as loud as they were before the input
    /// was recalibrated (2026-11-11: about +14 and +22 dB on a hard chord), so tones and
    /// mixes dialled in by ear keep their level...
    trim_db: f32,
    /// ...less this share of the drive (dB for dB), for a voice that stays clean long.
    trim_follow: f32,
    /// How the tone stack is voiced with its knobs flat.
    stack: Stack,
}

/// The tone stack's voicing: where its Mid knob works, and what the stack does with every
/// knob at noon (a scooped American stack, a British one with its mids forward).
#[derive(Debug, Clone, Copy)]
struct Stack {
    /// The Mid knob's bell, Hz.
    mid_hz: f32,
    /// The bell's gain with the knob at noon, dB.
    mid_db: f32,
    /// The treble shelf's gain with the knob at noon, dB.
    bright_db: f32,
}

/// A flat stack with its Mid at 700 Hz: the high-gain head's and the solid-state bass's.
const NEUTRAL_STACK: Stack = Stack {
    mid_hz: 700.0,
    mid_db: 0.0,
    bright_db: 0.0,
};
/// The British head at half gain about as loud as the crunch channel; the tube bass at no
/// gain about unity, as the solid-state one (its second stage's gain taken back).
const BRITISH_TRIM_DB: f32 = -8.0;
const TUBE_BASS_TRIM_DB: f32 = -2.0;

/// The knobs of an amp block.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AmpKnobs {
    pub voice: AmpVoice,
    /// The preamp's gain, 0 to 1 (the voice decides how much that is).
    pub gain: f32,
    /// The tone stack, 0 to 1 each (0.5 flat).
    pub bass: f32,
    pub mid: f32,
    pub treble: f32,
    /// The output level in dB.
    pub level_db: f32,
}

impl Default for AmpKnobs {
    fn default() -> Self {
        AmpKnobs {
            voice: AmpVoice::default(),
            gain: 0.5,
            bass: 0.5,
            mid: 0.5,
            treble: 0.5,
            level_db: 0.0,
        }
    }
}

/// A soft clip (a rational approximation of tanh), reaching ±1 at ±3 and staying there.
pub(crate) fn soft(x: f32) -> f32 {
    let x = x.clamp(-3.0, 3.0);
    x * (27.0 + x * x) / (27.0 + 9.0 * x * x)
}

/// One clipping stage in the oversampled domain: its coupling low cut and plate high cut.
#[derive(Debug, Clone, Copy, Default)]
struct Stage {
    couple: Biquad,
    plate: Biquad,
}

/// The stages on one sample at the fast rate.
fn clip(stages: &mut [Stage; STAGES], shape: VoiceShape, x: f32) -> f32 {
    let mut value = x;
    let used = shape.stages.min(STAGES);
    for (index, (stage, gain)) in stages
        .iter_mut()
        .zip(shape.stage_gain)
        .take(used)
        .enumerate()
    {
        let input = if index == 0 {
            value
        } else {
            stage.couple.process(value) * gain
        };
        let clipped = soft(input + shape.bias) - soft(shape.bias);
        value = stage.plate.process(clipped);
    }
    value
}

/// One channel of the amp.
#[derive(Debug, Clone)]
pub(crate) struct Amp {
    rate: f32,
    knobs: AmpKnobs,
    shape: VoiceShape,
    drive: f32,
    trim: f32,
    tight: Biquad,
    push: Biquad,
    oversampler: Oversampler,
    stages: [Stage; STAGES],
    dc: DcBlocker,
    tone: [Biquad; 3],
}

impl Amp {
    /// An amp for `sample_rate` with `knobs`. Allocates nothing.
    pub(crate) fn new(sample_rate: f32, knobs: AmpKnobs) -> Self {
        let mut amp = Amp {
            rate: sample_rate.max(1.0),
            knobs,
            shape: knobs.voice.shape(),
            drive: 1.0,
            trim: 1.0,
            tight: Biquad::default(),
            push: Biquad::default(),
            oversampler: Oversampler::new(sample_rate.max(1.0)),
            stages: [Stage::default(); STAGES],
            dc: DcBlocker::new(sample_rate),
            tone: [Biquad::default(); 3],
        };
        amp.set_knobs(knobs);
        amp
    }

    /// New knob values, keeping what it is playing (no allocation).
    pub(crate) fn set_knobs(&mut self, knobs: AmpKnobs) {
        let rate = self.rate;
        let fast = rate * OVERSAMPLE as f32;
        let shape = knobs.voice.shape();
        let db = shape.drive_db.0 + (shape.drive_db.1 - shape.drive_db.0) * knobs.gain;
        self.drive = 10.0_f32.powf(db / 20.0);
        let trim = shape.trim_db - shape.trim_follow * db + knobs.level_db;
        self.trim = 10.0_f32.powf(trim / 20.0);
        self.tight = self
            .tight
            .retuned(Biquad::highpass(rate, shape.tight, 0.707));
        self.push = self
            .push
            .retuned(Biquad::peaking(rate, shape.push.0, 0.7, shape.push.1));
        // The coupling between stages: 30 Hz, or for a voice that keeps the lows (a bass
        // amp's) 10 Hz, so a low B passes its second stage.
        let couple = if shape.tight < 30.0 { 10.0 } else { 30.0 };
        for stage in &mut self.stages {
            stage.couple = stage.couple.retuned(Biquad::highpass(fast, couple, 0.5));
            stage.plate = stage.plate.retuned(Biquad::lowpass(fast, shape.plate, 0.6));
        }
        let [bass, mid, treble] = &mut self.tone;
        let tone_db = |knob: f32| (knob.clamp(0.0, 1.0) - 0.5) * 24.0;
        *bass = bass.retuned(Biquad::shelf(rate, 120.0, tone_db(knobs.bass), false));
        let stack = shape.stack;
        *mid = mid.retuned(Biquad::peaking(
            rate,
            stack.mid_hz,
            0.7,
            tone_db(knobs.mid) + stack.mid_db,
        ));
        *treble = treble.retuned(Biquad::shelf(
            rate,
            3_000.0,
            tone_db(knobs.treble) + stack.bright_db,
            true,
        ));
        self.shape = shape;
        self.knobs = knobs;
    }

    /// Silence in every filter.
    pub(crate) fn reset(&mut self) {
        let filters = [&mut self.tight, &mut self.push]
            .into_iter()
            .chain(
                self.stages
                    .iter_mut()
                    .flat_map(|stage| [&mut stage.couple, &mut stage.plate]),
            )
            .chain(&mut self.tone);
        for filter in filters {
            filter.reset();
        }
        self.dc.reset();
        self.oversampler.reset();
    }

    /// One sample through the amp.
    pub(crate) fn process(&mut self, x: f32) -> f32 {
        let driven = self.push.process(self.tight.process(x * INPUT_PAD)) * self.drive;
        let (stages, shape) = (&mut self.stages, self.shape);
        let out = self
            .oversampler
            .run(driven, |value| clip(stages, shape, value));
        let toned = self
            .tone
            .iter_mut()
            .fold(self.dc.process(out), |value, filter| filter.process(value));
        toned * self.trim
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::indexing_slicing, clippy::arithmetic_side_effects)]

    use std::f32::consts::TAU;

    use super::*;

    const RATE: f32 = 48_000.0;

    fn sine(frequency: f32, level: f32, frames: usize) -> Vec<f32> {
        (0..frames)
            .map(|i| level * (TAU * frequency * i as f32 / RATE).sin())
            .collect()
    }

    fn rms(signal: &[f32]) -> f32 {
        (signal.iter().map(|x| x * x).sum::<f32>() / signal.len().max(1) as f32).sqrt()
    }

    /// The level of `frequency` in `signal` (one DFT bin).
    fn tone(signal: &[f32], frequency: f32) -> f32 {
        let (mut re, mut im) = (0.0_f32, 0.0_f32);
        for (i, x) in signal.iter().enumerate() {
            let phase = TAU * frequency * i as f32 / RATE;
            re += x * phase.cos();
            im += x * phase.sin();
        }
        2.0 * re.hypot(im) / signal.len() as f32
    }

    fn run(knobs: AmpKnobs, input: &[f32]) -> Vec<f32> {
        let mut amp = Amp::new(RATE, knobs);
        input.iter().map(|&x| amp.process(x)).collect()
    }

    #[test]
    fn more_gain_more_harmonics() {
        // 220 Hz for a whole number of periods in the measured part (0.25 s), quiet
        // enough that the voices differ before all of them clip to a square.
        let input = sine(220.0, 0.009, 24_000);
        let direct = AmpKnobs {
            ..AmpKnobs::default()
        };
        let mut previous = 0.0;
        for voice in [AmpVoice::Clean, AmpVoice::Crunch, AmpVoice::Lead] {
            let out = run(AmpKnobs { voice, ..direct }, &input);
            let tail = &out[12_000..];
            let fundamental = tone(tail, 220.0);
            let harmonics: f32 = (2..8).map(|h| tone(tail, 220.0 * h as f32)).sum();
            let ratio = harmonics / fundamental.max(1e-9);
            assert!(ratio > previous, "{voice:?}: {ratio} after {previous}");
            previous = ratio;
        }
        assert!(previous > 0.3, "the lead voice distorts: {previous}");
        let clean = run(
            AmpKnobs {
                voice: AmpVoice::Clean,
                ..direct
            },
            &input,
        );
        let tail = &clean[12_000..];
        let harmonics: f32 = (2..8).map(|h| tone(tail, 220.0 * h as f32)).sum();
        assert!(harmonics < 0.02 * tone(tail, 220.0), "clean stays clean");
    }

    #[test]
    fn little_aliasing() {
        // A high note clipped hard: its harmonics past 24 kHz must not fold back. 3 kHz
        // has harmonics at multiples of 3 kHz only; anything off that grid is aliasing.
        let input = sine(3_000.0, 0.15, 48_000);
        let knobs = AmpKnobs {
            voice: AmpVoice::Lead,
            gain: 1.0,
            treble: 0.5,
            ..AmpKnobs::default()
        };
        let out = run(knobs, &input);
        let tail = &out[24_000..];
        let wanted = tone(tail, 3_000.0);
        // 24 kHz - 3 kHz * 9 folds to 3 kHz too; take bins between the harmonics.
        let folded = [1_500.0, 4_500.0, 7_500.0, 10_500.0]
            .map(|f| tone(tail, f))
            .into_iter()
            .fold(0.0_f32, f32::max);
        assert!(folded < wanted * 0.03, "{folded} against {wanted}");
    }

    #[test]
    fn the_voices_keep_their_levels_and_silence_stays_silent() {
        // A string's level. Clean comes out as loud as it goes in; a crunch and a lead
        // louder, as they always were on real strings (their trims keep the levels tones
        // were dialled in with; a pure sine squares up in the lead, so higher than a chord).
        let input = sine(330.0, 0.06, 24_000);
        let levels = AmpVoice::ALL.map(|voice| {
            rms(&run(
                AmpKnobs {
                    voice,
                    gain: 0.0,
                    ..AmpKnobs::default()
                },
                &input,
            )[12_000..])
        });
        let db = |level: f32| 20.0 * (level / rms(&input[12_000..])).log10();
        let [clean, crunch, lead, bass, british, american, tube_bass] = levels.map(db);
        for (name, level) in [("solid-state", bass), ("tube", tube_bass)] {
            assert!(
                level.abs() < 3.0,
                "a {name} bass amp at no gain is unity: {level:.1} dB"
            );
        }
        assert!(clean.abs() < 3.0, "clean is unity: {clean:.1} dB");
        assert!(
            american.abs() < 3.0,
            "the American is unity: {american:.1} dB"
        );
        assert!(
            american < british && british < lead,
            "{american:.1} {british:.1} {lead:.1} dB"
        );
        assert!(
            clean < crunch && crunch < lead && lead < 36.0,
            "{clean:.1} {crunch:.1} {lead:.1} dB"
        );
        let out = run(AmpKnobs::default(), &[0.0; 4_800]);
        assert!(out.iter().all(|x| x.abs() < 1e-6));
    }

    #[test]
    fn the_bass_voice_keeps_the_low_end_and_breaks_up_only_when_hit_hard() {
        // A low B's fundamental (31 Hz) and the low E's (41 Hz) come through about as
        // loud as the mids (the guitar voices cut them before the clipping).
        let gain_at = |frequency: f32, voice: AmpVoice| {
            let input = sine(frequency, 0.01, 96_000);
            let out = run(
                AmpKnobs {
                    voice,
                    gain: 0.0,
                    ..AmpKnobs::default()
                },
                &input,
            );
            20.0 * (tone(&out[48_000..], frequency) / 0.01).log10()
        };
        for voice in [AmpVoice::Bass, AmpVoice::TubeBass] {
            let mids = gain_at(500.0, voice);
            for low in [31.0, 41.0] {
                let bass = gain_at(low, voice);
                assert!(
                    (bass - mids).abs() < 2.5,
                    "{voice:?} {low} Hz: {bass:.1} against {mids:.1} dB"
                );
            }
        }
        for low in [31.0, 41.0] {
            let lead = gain_at(low, AmpVoice::Lead) - gain_at(500.0, AmpVoice::Lead);
            assert!(lead < -10.0, "the lead voice cuts {low} Hz: {lead:.1} dB");
        }
        // At half gain a note at a soft bass's level (-26 dBFS peak) stays clean, a hard
        // one (-6 dBFS) growls.
        let distortion = |level: f32| {
            let input = sine(110.0, level, 48_000);
            let out = run(
                AmpKnobs {
                    voice: AmpVoice::Bass,
                    ..AmpKnobs::default()
                },
                &input,
            );
            let tail = &out[24_000..];
            let harmonics: f32 = (2..8).map(|h| tone(tail, 110.0 * h as f32)).sum();
            harmonics / tone(tail, 110.0).max(1e-9)
        };
        assert!(distortion(0.05) < 0.02, "soft: {}", distortion(0.05));
        assert!(distortion(0.5) > 0.1, "hard: {}", distortion(0.5));
    }

    #[test]
    fn every_channel_belongs_to_one_amp_and_bass_amps_have_one() {
        let mut channels: Vec<AmpVoice> = AmpKind::GUITAR
            .iter()
            .chain(&AmpKind::BASS)
            .flat_map(|kind| kind.channels().iter().copied())
            .collect();
        for voice in AmpVoice::ALL {
            assert_eq!(
                voice
                    .kind()
                    .channels()
                    .iter()
                    .filter(|v| **v == voice)
                    .count(),
                1
            );
        }
        channels.sort_by_key(|voice| AmpVoice::ALL.iter().position(|v| v == voice));
        assert_eq!(channels, AmpVoice::ALL);
        for kind in AmpKind::GUITAR {
            assert!(!kind.is_bass() && (1..=3).contains(&kind.channels().len()));
        }
        for kind in AmpKind::BASS {
            assert!(kind.is_bass() && kind.channels().len() == 1, "{kind:?}");
        }
        assert_eq!(AmpKind::ModernHighGain.channels().len(), 3);
    }

    #[test]
    fn the_american_stays_clean_longer_than_the_british() {
        let input = sine(220.0, 0.06, 24_000);
        let at = |voice| {
            let out = run(
                AmpKnobs {
                    voice,
                    ..AmpKnobs::default()
                },
                &input,
            );
            let tail = &out[12_000..];
            let harmonics: f32 = (2..8).map(|h| tone(tail, 220.0 * h as f32)).sum();
            harmonics / tone(tail, 220.0).max(1e-9)
        };
        let (american, british) = (at(AmpVoice::American), at(AmpVoice::British));
        assert!(american < 0.1, "American at half gain: {american}");
        assert!(british > 3.0 * american, "{british} against {american}");
    }

    #[test]
    fn the_tone_stack_moves_its_band() {
        let flat = Amp::new(RATE, AmpKnobs::default());
        let [bass, mid, treble] = flat.tone;
        assert!((bass.gain_at(RATE, 1_000.0) - 1.0).abs() < 0.05);
        assert!((mid.gain_at(RATE, 700.0) - 1.0).abs() < 0.01);
        let full = Amp::new(
            RATE,
            AmpKnobs {
                bass: 1.0,
                mid: 0.0,
                treble: 1.0,
                ..AmpKnobs::default()
            },
        );
        let [bass, mid, treble2] = full.tone;
        let db = |g: f32| 20.0 * g.log10();
        assert!((db(bass.gain_at(RATE, 30.0)) - 12.0).abs() < 1.0);
        assert!((db(mid.gain_at(RATE, 700.0)) + 12.0).abs() < 0.5);
        assert!((db(treble2.gain_at(RATE, 15_000.0)) - 12.0).abs() < 1.0);
        assert!((treble.gain_at(RATE, 100.0) - 1.0).abs() < 0.05);
    }
}
