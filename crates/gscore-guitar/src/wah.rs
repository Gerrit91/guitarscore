//! A wah pedal: a narrow resonant peak the pedal moves between the low mids (heel down,
//! "closed") and the upper mids (toe down, "open"), so a note says "wah" as it opens. The
//! pedal stands still, follows how hard the strings are played, rocks in time with the
//! song, or follows the wah signs (`o`, `+`) written in the score.

use std::f32::consts::{PI, TAU};

use crate::DelayNote;
use crate::filters::flushed;

/// What moves the pedal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WahMode {
    /// Nothing: it stands where the knob says (a "cocked" wah).
    #[default]
    Fixed,
    /// How hard the strings are played: a hard stroke opens it, and it closes as the note
    /// dies away (an envelope filter).
    Touch,
    /// The song's tempo: it rocks open and closed once every [`WahKnobs::note`].
    Tempo,
    /// The wah signs in the score: `o` opens it, `+` closes it, and it stays until the next.
    Signs,
}

impl WahMode {
    /// Every mode, as a user interface shows them.
    pub const ALL: [WahMode; 4] = [
        WahMode::Fixed,
        WahMode::Touch,
        WahMode::Tempo,
        WahMode::Signs,
    ];
}

/// The knobs of a wah block.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WahKnobs {
    pub mode: WahMode,
    /// Where the pedal stands: 0 heel down (closed) to 1 toe down (open). What moves it
    /// starts from here ([`WahMode::Touch`], [`WahMode::Tempo`]); with
    /// [`WahMode::Signs`] it stands here before the first sign.
    pub position: f32,
    /// How far it moves from there, 0 not at all to 1 all the way open. With
    /// [`WahMode::Signs`]: how far apart open and closed are, about the middle.
    pub range: f32,
    /// How readily [`WahMode::Touch`] opens it, 0 only for hard strokes to 1 for soft ones.
    pub sensitivity: f32,
    /// How long one rock of [`WahMode::Tempo`] is, open and closed again.
    pub note: DelayNote,
    /// How narrow and loud the peak is, 0 a gentle hill to 1 a sharp quack.
    pub resonance: f32,
    /// The share of the wah's sound, 0 dry to 1 only the wah.
    pub mix: f32,
}

impl Default for WahKnobs {
    fn default() -> Self {
        WahKnobs {
            mode: WahMode::Fixed,
            position: 0.0,
            range: 1.0,
            sensitivity: 0.5,
            note: DelayNote::Quarter,
            resonance: 0.5,
            mix: 1.0,
        }
    }
}

impl WahKnobs {
    /// Every value in its range (a hand-edited settings file can hold anything).
    pub fn sanitized(self) -> Self {
        let default = WahKnobs::default();
        let share = |value: f32, fallback: f32| {
            crate::knobs::fit(value, crate::knob_ranges::DEPTH, fallback)
        };
        WahKnobs {
            mode: self.mode,
            position: share(self.position, default.position),
            range: share(self.range, default.range),
            sensitivity: share(self.sensitivity, default.sensitivity),
            note: self.note,
            resonance: share(self.resonance, default.resonance),
            mix: share(self.mix, default.mix),
        }
    }
}

/// The peak with the heel and with the toe down, Hz.
const HEEL_HZ: f32 = 400.0;
const TOE_HZ: f32 = 2_200.0;
/// The peak's quality with the least and the most resonance.
const Q: (f32, f32) = (1.5, 8.0);
/// How much louder than the dry sound the peak is with the least and the most resonance,
/// linear: the rest of the spectrum is taken away, so the peak has to stand out.
const PEAK: (f32, f32) = (1.8, 3.6);
/// How much of the lows below the peak stays, linear: without them the wah is thin.
const LOWS: f32 = 0.25;
/// The pedal's own sluggishness (time constant, seconds): a foot takes a moment, and
/// nothing clicks.
const FOOT: f32 = 0.035;
/// How fast [`WahMode::Touch`] hears a stroke and lets go of it, seconds.
const ATTACK: f32 = 0.008;
const RELEASE: f32 = 0.18;
/// What [`WahMode::Touch`] takes off for what has been ringing a while (that share of a
/// slow level, time constant in seconds): in steady playing the level hardly falls between
/// the strokes, and the pedal would hang open instead of saying "wah" at each.
const HELD: f32 = 0.75;
const HELD_TIME: f32 = 0.2;
/// What it multiplies the rest by with the least and the most sensitivity: at 1 the pedal
/// is all the way open. Set by the modelled strings after the usual input trim (a single
/// string at f reaches about 0.12, a chord 0.2).
const TOUCH_GAIN: (f32, f32) = (4.0, 64.0);
/// The filter is worked out again every this many samples (a `tan` per sample is wasted).
const STEP: u32 = 8;

/// One side's filter: a state variable filter, which can be moved while it sounds.
#[derive(Debug, Clone, Copy, Default)]
struct Side {
    first: f32,
    second: f32,
}

/// The filter's numbers for where the pedal is.
#[derive(Debug, Clone, Copy, Default)]
struct Tuning {
    g: f32,
    damping: f32,
    scale: f32,
    peak: f32,
}

impl Side {
    fn process(&mut self, x: f32, tuning: &Tuning, mix: f32) -> f32 {
        let high = (x - (tuning.damping + tuning.g) * self.first - self.second) * tuning.scale;
        let band = tuning.g * high + self.first;
        let low = tuning.g * band + self.second;
        self.first = flushed(tuning.g * high + band);
        self.second = flushed(tuning.g * band + low);
        // Something odd came in: start again rather than keep it.
        if !(self.first.is_finite() && self.second.is_finite()) {
            *self = Side::default();
            return x;
        }
        let wet = tuning.damping * band * tuning.peak + low * LOWS;
        x * (1.0 - mix) + wet * mix
    }
}

/// The wah of one chain block.
#[derive(Debug, Clone)]
pub(crate) struct Wah {
    rate: f32,
    knobs: WahKnobs,
    sides: [Side; 2],
    tuning: Tuning,
    /// Where the pedal is now.
    pedal: f32,
    /// How loud the strings are now, before the chain, and the level [`WahMode::Touch`]
    /// makes of it.
    picking: f32,
    level: f32,
    held: f32,
    /// Where [`WahMode::Tempo`] is in its rock, 0 to 1, and how far it goes a sample.
    phase: f32,
    bpm: f32,
    /// The sign in force: whether it opens the pedal.
    sign: Option<bool>,
    countdown: u32,
}

impl Wah {
    /// A wah for `sample_rate` with `knobs`.
    pub(crate) fn new(sample_rate: f32, knobs: WahKnobs) -> Self {
        let mut wah = Wah {
            rate: sample_rate.max(1.0),
            knobs: knobs.sanitized(),
            sides: [Side::default(); 2],
            tuning: Tuning::default(),
            pedal: 0.0,
            picking: 0.0,
            level: 0.0,
            held: 0.0,
            phase: 0.0,
            bpm: 120.0,
            sign: None,
            countdown: 0,
        };
        wah.pedal = wah.target();
        wah.retune();
        wah
    }

    /// New knob values; the pedal moves there (no allocation).
    pub(crate) fn set_knobs(&mut self, knobs: WahKnobs) {
        self.knobs = knobs.sanitized();
    }

    /// Silence in the filter and the pedal at rest. The sign in force stays: the song's.
    pub(crate) fn reset(&mut self) {
        self.sides = [Side::default(); 2];
        self.picking = 0.0;
        self.level = 0.0;
        self.held = 0.0;
        self.phase = 0.0;
        self.countdown = 0;
        self.pedal = self.target();
        self.retune();
    }

    /// The tempo as played, and while the song plays where it is, in quarter notes: the
    /// pedal rocks on its beats.
    pub(crate) fn set_song(&mut self, bpm: f32, beats: Option<f64>) {
        if bpm.is_finite() && bpm > 0.0 {
            self.bpm = bpm;
        }
        if let Some(beats) = beats.filter(|beats| beats.is_finite()) {
            let length = f64::from(self.knobs.note.quarters());
            self.phase = (beats / length).rem_euclid(1.0) as f32;
        }
    }

    /// The peak of the strings reaching the chain in the buffer that comes next.
    pub(crate) fn set_picking(&mut self, peak: f32) {
        if peak.is_finite() {
            self.picking = peak;
        }
    }

    /// The sign in force: `Some(true)` open, `Some(false)` closed, `None` none yet.
    pub(crate) fn set_sign(&mut self, sign: Option<bool>) {
        self.sign = sign;
    }

    /// Where the pedal is going.
    fn target(&self) -> f32 {
        let WahKnobs {
            mode,
            position,
            range,
            sensitivity,
            ..
        } = self.knobs;
        let opened = |share: f32| position + (1.0 - position) * range * share;
        match mode {
            WahMode::Fixed => position,
            WahMode::Touch => {
                let (least, most) = TOUCH_GAIN;
                let gain = least * (most / least).powf(sensitivity);
                opened(((self.level - self.held * HELD) * gain).clamp(0.0, 1.0))
            }
            WahMode::Tempo => opened(0.5 - 0.5 * (TAU * self.phase).cos()),
            WahMode::Signs => match self.sign {
                Some(true) => 0.5 + 0.5 * range,
                Some(false) => 0.5 - 0.5 * range,
                None => position,
            },
        }
    }

    /// Moves the pedal on by [`STEP`] samples and tunes the filter to it.
    fn retune(&mut self) {
        let share = 1.0 - (-(STEP as f32) / (FOOT * self.rate)).exp();
        // Touch has its own attack and release; the foot would only blur them.
        let share = if self.knobs.mode == WahMode::Touch {
            1.0
        } else {
            share
        };
        self.pedal += (self.target() - self.pedal) * share;
        let corner = HEEL_HZ * (TOE_HZ / HEEL_HZ).powf(self.pedal.clamp(0.0, 1.0));
        let resonance = self.knobs.resonance;
        let g = (PI * corner.min(self.rate * 0.45) / self.rate).tan();
        let damping = 1.0 / (Q.0 * (Q.1 / Q.0).powf(resonance));
        self.tuning = Tuning {
            g,
            damping,
            scale: 1.0 / (1.0 + g * (g + damping)),
            peak: PEAK.0 * (PEAK.1 / PEAK.0).powf(resonance),
        };
    }

    /// One frame through the wah. Both sides share the pedal: a mono signal stays mono.
    pub(crate) fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        let time = if self.picking > self.level {
            ATTACK
        } else {
            RELEASE
        };
        let share = 1.0 / (time * self.rate).max(1.0);
        self.level = flushed(self.level + (self.picking - self.level) * share);
        let share = 1.0 / (HELD_TIME * self.rate).max(1.0);
        self.held = flushed(self.held + (self.level - self.held) * share);
        if self.countdown == 0 {
            self.retune();
            self.countdown = STEP;
        }
        self.countdown = self.countdown.saturating_sub(1);
        let step = self.bpm / 60.0 / self.knobs.note.quarters() / self.rate;
        self.phase = (self.phase + step).fract();
        let mix = self.knobs.mix;
        let [one, other] = &mut self.sides;
        (
            one.process(left, &self.tuning, mix),
            other.process(right, &self.tuning, mix),
        )
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::indexing_slicing, clippy::arithmetic_side_effects)]

    use super::*;

    const RATE: f32 = 48_000.0;

    fn sine(hz: f32, i: usize) -> f32 {
        (TAU * hz * i as f32 / RATE).sin()
    }

    /// The level of a sine at `hz` once the pedal of `wah` has settled.
    fn level(wah: &Wah, hz: f32) -> f32 {
        let mut wah = wah.clone();
        let out: Vec<f32> = (0..24_000)
            .map(|i| wah.process(sine(hz, i), 0.0).0)
            .collect();
        let tail = &out[14_400..];
        (2.0 * tail.iter().map(|x| x * x).sum::<f32>() / tail.len() as f32).sqrt()
    }

    fn wah(knobs: WahKnobs) -> Wah {
        Wah::new(RATE, knobs)
    }

    fn fixed(position: f32) -> Wah {
        wah(WahKnobs {
            position,
            ..WahKnobs::default()
        })
    }

    #[test]
    fn the_pedal_moves_the_peak_from_the_low_to_the_upper_mids() {
        let (heel, toe) = (fixed(0.0), fixed(1.0));
        assert!(level(&heel, HEEL_HZ) > 1.5, "the peak stands out");
        assert!(level(&toe, TOE_HZ) > 1.5);
        assert!(level(&heel, HEEL_HZ) > 4.0 * level(&heel, TOE_HZ));
        assert!(level(&toe, TOE_HZ) > 4.0 * level(&toe, HEEL_HZ));
        // Dry, nothing changes.
        let dry = wah(WahKnobs {
            mix: 0.0,
            ..WahKnobs::default()
        });
        assert!((level(&dry, 700.0) - 1.0).abs() < 0.01);
    }

    #[test]
    fn the_signs_open_and_close_it_and_it_stays() {
        let mut wah = wah(WahKnobs {
            mode: WahMode::Signs,
            position: 0.5,
            ..WahKnobs::default()
        });
        let settled = |wah: &mut Wah| {
            for _ in 0..24_000 {
                wah.process(0.0, 0.0);
            }
            wah.pedal
        };
        assert!((settled(&mut wah) - 0.5).abs() < 0.01, "no sign yet");
        wah.set_sign(Some(true));
        // A foot, not a switch: on its way after ten milliseconds.
        for _ in 0..480 {
            wah.process(0.0, 0.0);
        }
        assert!(wah.pedal > 0.55 && wah.pedal < 0.8, "{}", wah.pedal);
        assert!(settled(&mut wah) > 0.99);
        assert!(settled(&mut wah) > 0.99, "it stays open");
        wah.set_sign(Some(false));
        assert!(settled(&mut wah) < 0.01);
        // Signs mean nothing to the other modes.
        let mut other = fixed(0.4);
        other.set_sign(Some(true));
        assert!((settled(&mut other) - 0.4).abs() < 0.01);
    }

    #[test]
    fn a_hard_stroke_opens_it_further_than_a_soft_one() {
        let knobs = WahKnobs {
            mode: WahMode::Touch,
            position: 0.1,
            ..WahKnobs::default()
        };
        let reach = |volume: f32| {
            let mut wah = wah(knobs);
            wah.set_picking(volume);
            let mut open = 0.0_f32;
            for i in 0..48_000 {
                wah.process(volume * sine(330.0, i), 0.0);
                open = open.max(wah.pedal);
            }
            assert!(wah.pedal < open - 0.02, "it closes while the note is held");
            wah.set_picking(0.0);
            for _ in 0..48_000 {
                wah.process(0.0, 0.0);
            }
            assert!((wah.pedal - 0.1).abs() < 0.02, "closed again");
            open
        };
        let (soft, hard) = (reach(0.02), reach(0.2));
        assert!(soft > 0.12 && hard > soft + 0.3, "{soft} {hard}");
    }

    #[test]
    fn it_rocks_on_the_beats_of_the_song() {
        let mut wah = wah(WahKnobs {
            mode: WahMode::Tempo,
            position: 0.0,
            ..WahKnobs::default()
        });
        // From the third beat on, a quarter note at 120 is half a second.
        wah.set_song(120.0, Some(2.0));
        let mut places = Vec::new();
        for _ in 0..4 {
            for _ in 0..12_000 {
                wah.process(0.0, 0.0);
            }
            places.push(wah.pedal);
        }
        // (The foot is a little late.)
        assert!(places[0] > 0.8 && places[2] > 0.8, "{places:?}");
        assert!(places[1] < 0.2 && places[3] < 0.2, "{places:?}");
    }

    #[test]
    fn nothing_odd_comes_out() {
        let mut wah = wah(WahKnobs {
            mode: WahMode::Tempo,
            note: DelayNote::SixteenthTriplet,
            resonance: 1.0,
            position: 0.0,
            ..WahKnobs::default()
        });
        wah.set_song(300.0, Some(f64::NAN));
        wah.set_song(f32::NAN, None);
        for i in 0..48_000 {
            let x = if i == 100 { f32::NAN } else { sine(900.0, i) };
            let (l, r) = wah.process(x, x);
            assert!(
                i == 100 || (l.is_finite() && l.abs() < 8.0 && l == r),
                "{i}: {l}"
            );
        }
    }
}
