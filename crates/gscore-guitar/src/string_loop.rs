//! One vibrating loop of a string: a delay line with its loss filter and stiffness
//! allpasses, tuned exactly (the line's delay plus the filters' phase delay at the
//! fundamental is one period). A string has two of them, one per direction of vibration
//! ([`crate::StringVoice`]).

use std::f32::consts::TAU;

use crate::delay::{DelayLine, MIN_DELAY, Taps};
use crate::filters::{
    Allpass, Biquad, OnePole, SteepShelf, allpass_delay, one_pole_delay, one_pole_for_gain,
    one_pole_for_ratio, one_pole_gain, shelf_delay, shelf_for_ratio, shelf_gain,
};

/// Most allpass stages for stiffness.
pub(crate) const MAX_STIFFNESS_STAGES: usize = 4;
/// The partials an inharmonicity is fitted on: up to this many, and up to this frequency
/// (Hz) or 40 % of the sample rate.
const DISPERSION_PARTIALS: usize = 16;
const DISPERSION_TOP: f32 = 5_000.0;
/// The steps of the coefficient's search (golden section): a few millicents.
const DISPERSION_STEPS: usize = 30;
/// The frequency the high decay time is measured at, Hz.
const BRILLIANCE_AT: f32 = 2_000.0;
/// Where the loop's [`Evening`] matches its line's interpolation to the read halfway
/// between two samples, Hz (or 40 % of the sample rate): matched there, it matches within
/// 0.01 dB a pass at every fraction from 3 to 8 kHz (and gives up to 1 dB a pass too little
/// at 16 kHz, where the loss filter has taken nearly everything).
const EVEN_AT: f32 = 8_000.0;
/// The samples [`Evening`] delays everything by (its middle tap).
const EVENING_DELAY: f32 = 2.0;

/// Takes off the highs what the line's interpolation leaves on them: read at a fraction
/// near a whole sample, the interpolation passes the highs untouched, read halfway between
/// two it takes them down (0.23 dB a pass at 8 kHz at 48 kHz), and a note's highs rang up
/// to 18 dB longer over a second where its period fell near a whole number of samples
/// (2026-12-18: the steel's G string at frets 13-16 and a string tuned to G# at 14, heard
/// as a buzz; a few cents moved a note from one to the other). Every pitch's highs now die
/// as a read halfway gives, as most notes' did. A symmetric five-tap filter, `1 - b (1 -
/// cos w)²` (no phase but its delay of [`EVENING_DELAY`]), whose loss grows with frequency
/// as the interpolation's does.
#[derive(Debug, Clone, Copy, Default)]
struct Evening {
    /// The last four inputs, newest first.
    history: [f32; 4],
    b: f32,
}

impl Evening {
    #[inline]
    fn process(&mut self, x: f32) -> f32 {
        let [x1, x2, x3, x4] = self.history;
        let b = self.b;
        let y = (1.0 - 1.5 * b) * x2 + b * (x1 + x3) - 0.25 * b * (x + x4);
        self.history = [x, x1, x2, x3];
        y
    }
}
/// The most the loop may amplify per pass: the loop's zero-frequency mode must decay, so a
/// loss filter may not take more off the fundamental than this leaves room for. When the
/// brilliance asked for would need more, the highs are relaxed instead (see
/// [`Loop::update`]).
const MAX_LOOP_GAIN: f32 = 0.999_95;

/// The coefficient of [`MAX_STIFFNESS_STAGES`] stiffness allpasses that makes a loop at
/// `frequency` inharmonic by `b` (partial `n` at `n f sqrt((1 + b n²) / (1 + b))`, the
/// fundamental kept exact by the tuning): the coefficient whose phase delay, falling with
/// frequency, shortens the loop for each partial by what its target needs, fitted in the
/// least squares over the first partials, each weighted by `1 / n⁴`: one coefficient cannot
/// follow the stretch over 16 partials, and fitted evenly the low ones, which the ear
/// follows, came out up to 1.5 times as stretched as asked (2026-12-02: chords heard
/// out of tune under distortion; a drop A's 4th partial +15 cents for +9). Now partials
/// 2-8 lie within 2 cents of their target; the high ones stretch less than asked. 0 (no
/// allpass) for no inharmonicity. A search,
/// so made once per note (a bend keeps it). Allocates nothing.
pub(crate) fn dispersion(sample_rate: f32, frequency: f32, b: f32) -> f32 {
    // Not a number counts as none too.
    let usable = |value: f32| value.is_finite() && value > 0.0;
    if !usable(b) || !usable(frequency) || !usable(sample_rate) {
        return 0.0;
    }
    let w1 = TAU * frequency / sample_rate;
    let period = TAU / w1;
    let top = DISPERSION_TOP.min(0.4 * sample_rate);
    let partials = ((top / frequency) as usize).min(DISPERSION_PARTIALS);
    if partials < 2 {
        return 0.0;
    }
    let stages = MAX_STIFFNESS_STAGES as f32;
    let error = |c: f32| {
        let at_fundamental = allpass_delay(c, w1);
        let mut sum = 0.0_f32;
        for n in 2..=partials {
            let n = n as f32;
            let wn = w1 * n * ((1.0 + b * n * n) / (1.0 + b)).sqrt();
            if wn >= 3.0 {
                break;
            }
            // How much shorter the loop must be for this partial, and how much shorter the
            // allpasses make it.
            let wanted = period - TAU * n / wn;
            let made = stages * (at_fundamental - allpass_delay(c, wn));
            sum += (made - wanted) * (made - wanted) / (n * n * n * n);
        }
        sum
    };
    let ratio = 0.5 * (5.0_f32.sqrt() - 1.0);
    // A low string asks for coefficients near -1 (2026-11-28: -0.96 on a bass's low B; the
    // search stopped at -0.95, so the bass got under half its stretch). The allpasses
    // together may take at most half the loop, whose delay line keeps the rest.
    let most = 0.5 * period / stages;
    let (mut lo, mut hi) = (((1.0 - most) / (1.0 + most)).max(-0.995), 0.0_f32);
    let mut a = hi - ratio * (hi - lo);
    let mut c = lo + ratio * (hi - lo);
    let (mut fa, mut fc) = (error(a), error(c));
    for _ in 0..DISPERSION_STEPS {
        if fa < fc {
            hi = c;
            c = a;
            fc = fa;
            a = hi - ratio * (hi - lo);
            fa = error(a);
        } else {
            lo = a;
            a = c;
            fa = fc;
            c = lo + ratio * (hi - lo);
            fc = error(c);
        }
    }
    let best = 0.5 * (lo + hi);
    if best.is_finite() { best } else { 0.0 }
}

/// What a loop is tuned to: its pitch, how long its fundamental and its highs around
/// 2 kHz take to fall 60 dB, its stiffness, and where the loss filter is a shelf (`corner`,
/// Hz: flat below it, and above it falling to a floor, so the top rings about as long as
/// the highs around 2 kHz; 0 for a plain lowpass). `sections` 2 is a palm's second-order
/// shelf (flat almost to its corner, then steep), 1 a ringing string's first-order treble
/// shelf.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Tuning {
    pub(crate) frequency: f32,
    pub(crate) decay: f32,
    pub(crate) high_decay: f32,
    pub(crate) stiffness: f32,
    pub(crate) stages: usize,
    pub(crate) corner: f32,
    pub(crate) sections: usize,
}

/// One loop.
#[derive(Debug, Clone)]
pub(crate) struct Loop {
    line: DelayLine,
    loss: OnePole,
    /// A palm's loss filter instead of `loss`: the second-order shelf, and its design.
    steep: Option<Biquad>,
    steep_design: Option<SteepShelf>,
    stiffness: [Allpass; MAX_STIFFNESS_STAGES],
    stages: usize,
    /// The interpolation's evening, and what it is set from: `(cos k w, sin k w)` at
    /// [`EVEN_AT`], how loud a read halfway leaves that tone, and `1 / (1 - cos w)²`, at
    /// the sample rate they were made for.
    evening: Evening,
    even_rate: f32,
    even_basis: [(f32, f32); 4],
    even_halfway: f32,
    even_scale: f32,
    gain: f32,
    delay: f32,
    /// The line's read position for `taps_for`, the delay it was worked out for (so a
    /// delay that holds is not worked out again every sample).
    taps: Taps,
    taps_for: f32,
    delay_target: f32,
    delay_step: f32,
    glide_left: usize,
    /// The loss filter last designed, and for which pitch and decay times (the design is
    /// a search, so it is only redone when one of them changes).
    design: (f32, f32, f32, f32, usize),
    darkness: f32,
    zero: f32,
    /// One whole period at the pitch the loop is tuned to, in samples (its line's delay
    /// plus its filters' phase delay at the fundamental).
    full_period: f32,
    /// A strike still going in: added where the wave leaves the line, one sample a step
    /// from `strike_at` to `strike_len` (so it is heard at once, and the loop's filters
    /// take it round like the rest of the wave).
    strike: Vec<f32>,
    strike_at: usize,
    strike_len: usize,
    /// The strike going in is a recorded pluck, longer than a period on purpose: it is not
    /// cut to one period when the loop retunes.
    strike_whole: bool,
    /// What is heard of the loop (which runs in its own units, untouched by a contact).
    /// A contact takes it from `level_from` to `level_target` along an S-curve (on a log
    /// scale) over `level_fade` samples, `level_left` of them still to go: it starts and
    /// ends gently (falling at once, it put a kink in the note).
    level: f32,
    level_from: f32,
    level_target: f32,
    level_fade: usize,
    /// The gain gliding to the one designed last, by `gain_step` for `gain_left` samples.
    gain_step: f32,
    gain_left: usize,
    /// The stiffness allpasses' coefficient gliding to the one designed last.
    stiffness_step: f32,
    stiffness_left: usize,
    level_left: usize,
    /// How many samples a contact takes (from the sample rate, at the last update).
    contact_fade: usize,
}

/// How long the pick or finger touching a vibrating string takes its vibration down to
/// what is left of it, in seconds.
pub(crate) const CONTACT_SECONDS: f32 = 0.004;
/// Below this level the line is scaled back to the wave itself (exact, and rare: a few
/// strikes in a row on a ringing string).
const RENORMALIZE: f32 = 1e-3;

impl Loop {
    /// A loop holding at least `samples` of delay, with room for a strike of `strike`
    /// samples.
    pub(crate) fn new(samples: usize, strike: usize) -> Self {
        let line = DelayLine::new(samples);
        Loop {
            taps: line.taps(MIN_DELAY),
            taps_for: MIN_DELAY,
            line,
            loss: OnePole::default(),
            steep: None,
            steep_design: None,
            stiffness: [Allpass::default(); MAX_STIFFNESS_STAGES],
            stages: 0,
            evening: Evening::default(),
            even_rate: 0.0,
            even_basis: [(1.0, 0.0); 4],
            even_halfway: 1.0,
            even_scale: 0.0,
            gain: 0.0,
            delay: MIN_DELAY,
            delay_target: MIN_DELAY,
            delay_step: 0.0,
            glide_left: 0,
            design: (0.0, 0.0, 0.0, 0.0, 0),
            darkness: 0.0,
            zero: 0.0,
            full_period: MIN_DELAY,
            strike: crate::convolver::touched(strike.max(4), 0.0, 1.0),
            strike_at: 0,
            strike_len: 0,
            strike_whole: false,
            level: 1.0,
            level_from: 1.0,
            level_target: 1.0,
            level_fade: 0,
            level_left: 0,
            contact_fade: 0,
            gain_step: 0.0,
            gain_left: 0,
            stiffness_step: 0.0,
            stiffness_left: 0,
        }
    }

    /// One whole period of the loop at its pitch, in samples.
    pub(crate) fn full_period(&self) -> f32 {
        self.full_period
    }

    /// Retunes the loop; the delay glides to its new value over `glide` samples (at once
    /// if 0).
    pub(crate) fn update(&mut self, sample_rate: f32, tuning: Tuning, glide: usize) {
        let frequency = tuning.frequency.max(8.0);
        self.contact_fade = (CONTACT_SECONDS * sample_rate) as usize;
        let w = (TAU * frequency / sample_rate).min(3.0);
        // The loop's gain per period that decays 60 dB in `decay` seconds, for the
        // fundamental and for the harmonics around 2 kHz: the loss filter takes the highs
        // down at their own rate, the same on every string (a low string goes round its
        // loop less often, so a fixed filter would let its highs ring far too long).
        let per_period = |decay: f32| 10.0_f32.powf(-3.0 / (decay.max(0.002) * frequency));
        let sections = if tuning.corner > 0.0 {
            tuning.sections.clamp(1, 2)
        } else {
            0
        };
        let key = (
            frequency,
            tuning.decay,
            tuning.high_decay,
            tuning.corner,
            sections,
        );
        if key != self.design {
            self.design = key;
            let high = (TAU * BRILLIANCE_AT / sample_rate).min(3.0);
            let ratio = per_period(tuning.high_decay) / per_period(tuning.decay);
            let corner = (TAU * tuning.corner / sample_rate).min(3.0);
            // The least the loss filter may take off the fundamental if the loop's gain is
            // to stay under [`MAX_LOOP_GAIN`]. A dark string (its highs at 2 kHz dying
            // quickly) needs a steep filter, and at a high pitch the fundamental is only an
            // octave or so below the brilliance, so that filter takes a lot off the
            // fundamental too; more than the loop can make up. Then the highs ring longer
            // than asked: the fundamental's sustain is what the player hears.
            let wanted = per_period(tuning.decay) / MAX_LOOP_GAIN;
            let shelved = high > w * 1.2 && corner > w && corner < high;
            self.steep_design = None;
            let (mut darkness, mut zero) = if high <= w * 1.2 {
                (0.0, 0.0)
            } else if sections == 2 && shelved {
                // A palm: the second-order shelf (no first-order loss).
                self.steep_design = Some(SteepShelf::for_ratio(
                    w,
                    high,
                    corner,
                    ratio,
                    wanted.min(1.0),
                ));
                (0.0, 0.0)
            } else if sections == 1 && shelved {
                shelf_for_ratio(w, high, corner, ratio)
            } else {
                (one_pole_for_ratio(w, high, ratio), 0.0)
            };
            if self.steep_design.is_none() && zero > 0.0 {
                if shelf_gain(darkness, zero, w) < wanted {
                    if wanted >= 1.0 {
                        zero = darkness;
                    } else {
                        // A larger zero takes less off the fundamental, up to the pole
                        // itself (where the shelf is flat and its gain is 1).
                        let (mut lo, mut hi) = (zero, darkness);
                        for _ in 0..24 {
                            let mid = 0.5 * (lo + hi);
                            if shelf_gain(darkness, mid, w) < wanted {
                                lo = mid;
                            } else {
                                hi = mid;
                            }
                        }
                        zero = hi;
                    }
                }
            } else if one_pole_gain(darkness, w) < wanted {
                // Less dark, so the highs ring longer than asked (the only way to keep the
                // fundamental's decay).
                darkness = darkness.min(one_pole_for_gain(w, wanted));
                zero = zero.min(darkness);
            }
            self.darkness = darkness;
            self.zero = zero;
        }
        let darkness = self.darkness.clamp(0.0, 0.995);
        let zero = self.zero.clamp(0.0, darkness);
        self.loss.set(darkness, zero);
        let (loss_gain, loss_delay) = if let Some(shelf) = self.steep_design {
            // Switching filters hands over what the other was filtering, so it adds no
            // click.
            let (x, y) = self.loss.last();
            let biquad = shelf.biquad();
            self.steep = Some(match self.steep.take() {
                Some(old) => old.retuned(biquad),
                None => biquad.primed(x, y),
            });
            (shelf.gain(w), shelf.delay(w))
        } else {
            if let Some(old) = self.steep.take() {
                let (x, y) = old.last();
                self.loss.prime(x, y);
            }
            if zero == 0.0 {
                (one_pole_gain(darkness, w), one_pole_delay(darkness, w))
            } else {
                (
                    shelf_gain(darkness, zero, w),
                    shelf_delay(darkness, zero, w),
                )
            }
        };
        // The gain glides there sample by sample over the coming block: a damped string's
        // gain falls a long way within a few blocks, and in steps it left steps in the
        // wave that went round as clicks (2026-11-28, heard on bass notes ending damped).
        let gain = (per_period(tuning.decay) / loss_gain).min(MAX_LOOP_GAIN);
        if glide == 0 {
            self.gain = gain;
            self.gain_left = 0;
        } else {
            self.gain_step = (gain - self.gain) / glide as f32;
            self.gain_left = glide;
        }
        self.stages = tuning.stages.min(MAX_STIFFNESS_STAGES);
        // The stiffness glides with the delay: its allpasses hold much of a low string's
        // wave, and a new coefficient at once under it is a click (2026-11-28: a picked
        // bass note changing fret while the string rang).
        if glide == 0 {
            self.stiffness_step = 0.0;
            self.stiffness_left = 0;
            for stage in &mut self.stiffness {
                stage.c = tuning.stiffness;
            }
        } else {
            let now = self
                .stiffness
                .first()
                .map_or(tuning.stiffness, |stage| stage.c);
            self.stiffness_step = (tuning.stiffness - now) / glide as f32;
            self.stiffness_left = glide;
        }
        let filters =
            loss_delay + self.stages as f32 * allpass_delay(tuning.stiffness, w) + EVENING_DELAY;
        if sample_rate.to_bits() != self.even_rate.to_bits() {
            self.even_rate = sample_rate;
            let even = TAU * EVEN_AT.min(0.4 * sample_rate) / sample_rate;
            let mut k = 0.0_f32;
            self.even_basis = [(); 4].map(|()| {
                let basis = ((k * even).cos(), (k * even).sin());
                k += 1.0;
                basis
            });
            self.even_halfway =
                DelayLine::loudness(&self.line.taps(MIN_DELAY + 0.5), &self.even_basis);
            self.even_scale = 1.0 / (1.0 - even.cos()).powi(2).max(1e-6);
        }
        let target = (sample_rate / frequency - filters).clamp(MIN_DELAY, self.line.max_delay());
        // For the delay it goes to: a glide (a block's, or a bend's) moves the fraction
        // little between updates, and worked out every sample it made the strings half
        // as slow again.
        self.evening.b = self.evening_for(&self.line.taps(target));
        self.delay_target = target;
        // The period the loop really has: shorter than the pitch's when the line cannot hold
        // it (a pitch below the voice's lowest), and a strike longer than that would pile
        // onto itself.
        self.full_period = target + filters;
        // A strike still going in is one period of the pitch it was made for: after a jump
        // to a shorter period (a legato note on a long strike) what is left of it would
        // go round the loop again and again while it goes in.
        if !self.strike_whole {
            let most = self
                .strike_at
                .saturating_add(self.full_period.ceil() as usize);
            self.strike_len = self.strike_len.min(most);
        }
        // Already there: no glide (adding a step of 0 every sample would change nothing).
        if glide == 0 || target.to_bits() == self.delay.to_bits() {
            self.delay = target;
            self.glide_left = 0;
        } else {
            self.delay_step = (target - self.delay) / glide as f32;
            self.glide_left = glide;
        }
    }

    /// Forgets the loss design, so the next update makes it again (a new model).
    pub(crate) fn redesign(&mut self) {
        self.design = (0.0, 0.0, 0.0, 0.0, 0);
    }

    /// One sample: what leaves the line (before this pass's losses), or `None` when a
    /// value broke (the loop must then be muted).
    pub(crate) fn step(&mut self) -> Option<f32> {
        if self.glide_left > 0 {
            self.delay += self.delay_step;
            self.glide_left = self.glide_left.saturating_sub(1);
        }
        // The read position is worked out once for a delay that holds; a slow settle
        // moves the delay by less than a bit for many samples, so it holds then too. While
        // it really moves (a bend, a slide) it is worked out every sample without keeping
        // it (keeping it costs more than it saves). Compared bit for bit, so a delay that
        // is not a number (never equal to itself) goes to `taps`.
        let tap = if self.delay.to_bits() == self.taps_for.to_bits() {
            self.line.read_at(&self.taps)
        } else if self.glide_left > 0 {
            self.line.read(self.delay)
        } else {
            self.taps = self.line.taps(self.delay);
            self.taps_for = self.delay;
            self.line.read_at(&self.taps)
        };
        if self.gain_left > 0 {
            self.gain += self.gain_step;
            self.gain_left = self.gain_left.saturating_sub(1);
        }
        if self.stiffness_left > 0 {
            for stage in &mut self.stiffness {
                stage.c += self.stiffness_step;
            }
            self.stiffness_left = self.stiffness_left.saturating_sub(1);
        }
        if self.level_left > 0 {
            self.level_left = self.level_left.saturating_sub(1);
            let x = 1.0 - self.level_left as f32 / self.level_fade.max(1) as f32;
            let shape = x * x * (3.0 - 2.0 * x);
            self.level = self.level_from
                * (self.level_target / self.level_from.max(f32::MIN_POSITIVE)).powf(shape);
        }
        // The loop runs in its own units (line and filters alike, untouched by a contact);
        // what is heard is that times the level. A strike is heard as it is and goes in
        // divided by the level now, so what goes in stays continuous however the level
        // moves (divided by the level the contact ends on, the rest of a pluck still going
        // in jumped as a new strike began: fast picked notes, 2026-11-28). What goes in
        // during a contact comes round a little softer, once: the first 4 ms of a strike
        // on a vibrating string.
        let (heard, into_loop) = if self.strike_at < self.strike_len {
            let add = self.strike.get(self.strike_at).copied().unwrap_or(0.0);
            self.strike_at = self.strike_at.saturating_add(1);
            (
                tap * self.level + add,
                tap + add / self.level.max(RENORMALIZE * RENORMALIZE),
            )
        } else {
            (tap * self.level, tap)
        };
        let tap = heard;
        let mut y = match &mut self.steep {
            Some(steep) => steep.process(into_loop),
            None => self.loss.process(into_loop),
        };
        y *= self.gain;
        for stage in self.stiffness.iter_mut().take(self.stages) {
            y = stage.process(y);
        }
        y = self.evening.process(y);
        if !y.is_finite() {
            return None;
        }
        self.line.push(y);
        Some(tap)
    }

    /// Strikes the loop: what vibrates is scaled by `contact`, and `count` samples of
    /// `shape(position)` (one period, oldest first) go in where the wave leaves the line.
    /// Allocates nothing (a period never exceeds the room made for the lowest pitch).
    pub(crate) fn strike(
        &mut self,
        contact: f32,
        count: usize,
        mut shape: impl FnMut(usize) -> f32,
    ) {
        // The contact takes the vibration down smoothly over [`CONTACT_SECONDS`] (see
        // `level`). Scaling the line at once against filters still holding the wave as it
        // was left a step where they meet, and it went round the loop as a click every
        // period (2026-11-28: half a low bass string's period sits in its stiffness
        // allpasses; heard as a crackle on repicked notes); a level gliding inside the loop
        // left the same filters behind while a pluck was going in (fast picked notes).
        if self.level < RENORMALIZE {
            self.rescale(self.level);
        }
        let fade = self.contact_fade.max(1);
        let end = if self.level_left > 0 {
            self.level_target
        } else {
            self.level
        };
        self.level_from = self.level;
        self.level_target = end * contact.max(1e-6);
        self.level_fade = fade;
        self.level_left = fade;
        // What is left of an earlier strike moves to the front and is taken down like the
        // vibration, smoothly over the contact: at once it was a step in what goes in, heard
        // at once and going round (2026-11-28: a recorded pluck still going in for about
        // 115 ms, so every fast picked note cut the one before; a crackle on picked bass).
        let left = self.strike_len.saturating_sub(self.strike_at);
        if left > 0 {
            self.strike.copy_within(self.strike_at..self.strike_len, 0);
        }
        let count = count.min(self.strike.len());
        let contact = contact.max(1e-6);
        let mut kept = 1.0_f32;
        let kept_step = self.level_step_of(contact, fade);
        for (position, sample) in self.strike.iter_mut().enumerate().take(count.max(left)) {
            if position < fade {
                kept *= kept_step;
            }
            let old = if position < left { *sample * kept } else { 0.0 };
            let new = if position < count {
                shape(position)
            } else {
                0.0
            };
            *sample = old + new;
        }
        self.strike_at = 0;
        self.strike_len = count.max(left);
        self.strike_whole = false;
    }

    /// Brings the loop's own units back to what is heard: everything it holds times
    /// `factor`, the level divided by it (exact: the whole loop alike, at one instant).
    fn rescale(&mut self, factor: f32) {
        self.line.scale(factor);
        for value in &mut self.evening.history {
            *value *= factor;
        }
        self.loss.scale(factor);
        if let Some(steep) = &mut self.steep {
            steep.scale(factor);
        }
        for stage in &mut self.stiffness {
            stage.scale(factor);
        }
        let factor = factor.max(f32::MIN_POSITIVE);
        self.level /= factor;
        self.level_from /= factor;
        self.level_target /= factor;
    }

    /// The step a sample that takes a level down to `contact` over `fade` samples.
    fn level_step_of(&self, contact: f32, fade: usize) -> f32 {
        contact.powf(1.0 / fade.max(1) as f32)
    }

    /// Whether a strike is still going in.
    pub(crate) fn striking(&self) -> bool {
        self.strike_at < self.strike_len
    }

    /// Like [`Loop::strike`], for a recorded pluck: all of it goes in, however many periods
    /// it lasts (up to the room made for the lowest pitch).
    pub(crate) fn strike_recorded(
        &mut self,
        contact: f32,
        count: usize,
        shape: impl FnMut(usize) -> f32,
    ) {
        self.strike(contact, count, shape);
        self.strike_whole = true;
    }

    /// Silence, nothing left in the loop.
    pub(crate) fn clear(&mut self) {
        self.line.clear();
        self.level = 1.0;
        self.level_from = 1.0;
        self.level_target = 1.0;
        self.level_fade = 0;
        self.level_left = 0;
        self.strike_at = 0;
        self.strike_len = 0;
        self.loss.reset();
        if let Some(steep) = &mut self.steep {
            steep.reset();
        }
        for stage in &mut self.stiffness {
            stage.reset();
        }
        self.evening.history = [0.0; 4];
    }

    /// The [`Evening`] for a line read at `taps`: what brings the interpolation's loudness
    /// at [`EVEN_AT`] down to a read halfway's.
    fn evening_for(&self, taps: &Taps) -> f32 {
        let loudness = DelayLine::loudness(taps, &self.even_basis);
        let b = (1.0 - self.even_halfway / loudness.max(1e-6)) * self.even_scale;
        if b.is_finite() {
            b.clamp(0.0, 0.25)
        } else {
            0.0
        }
    }
}
