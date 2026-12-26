//! A pitch shifter quick enough to play through: the sound is read from a short delay line
//! faster or slower than it is written. The reading place drifts, and when it leaves its
//! span it jumps to where the waveform is most like the one just heard, blended over.
//!
//! How far it drifts is a period of the lowest note that can come ([`LiveShift::set_lowest`]):
//! a guitar tuned to E comes out 1 to 14 ms late, 8 on the average ([`LiveShift::latency`]).
//! A stroke is heard by its edge, also over notes that ring, and the reading place jumps to
//! the front, so that the attack comes out within some 5 ms. Single notes and
//! power chords stay clean; a full chord has no place where all its strings repeat, so far
//! shifts of one sound rough. Splitting the sound into bands measured worse, not better.

/// The least the reading place is behind, seconds.
const NEAREST: f32 = 0.001;
/// The lowest note as long as nothing is known of the instrument: a low B.
pub(crate) const LOWEST: f32 = 61.7;
/// How many periods of the lowest note it drifts before it jumps.
const PERIODS: f32 = 1.05;
/// The least and the most it drifts, seconds (the most: a bass's low B).
const SPANS: (f32, f32) = (0.008, 0.036);
/// How long a jump is blended, seconds.
const FADE: f32 = 0.005;
/// The same after a stroke, whose edge covers it.
const STROKE_FADE: f32 = 0.002;
/// The least of the past two places are compared over, seconds.
const WINDOW: f32 = 0.008;
/// Where in its span the reading place is on the average.
const MIDDLE: f32 = 0.55;
/// How much likeness a place at the far end of the span must have more to be chosen.
const NEARER: f32 = 0.15;
/// The shortest jump, seconds.
const SHORTEST: f32 = 0.002;
/// After a stroke none is looked for, seconds.
const STROKE_REST: f32 = 0.03;
/// How much sharper than before the sound is when a string is struck.
const SHARPER: f32 = 1.7;
/// The sharpest moment of every millisecond is kept, for so many of them.
const KEPT: usize = 48;
/// The latest of them, which may be the stroke itself.
const LATEST: usize = 2;

/// A place being left: how far behind it is, how many frames ago the jump was, and how
/// alike the two places are (0 to 1).
#[derive(Clone, Copy)]
struct Leaving {
    delay: f32,
    at: f32,
    alike: f32,
    fade: f32,
}

/// Left and right, read at one place, so the stereo picture stands still.
pub(crate) struct LiveShift {
    line: Vec<[f32; 2]>,
    /// Where the next frame is written; the line's length is a power of two.
    write: usize,
    rate: f32,
    /// Frames read a frame.
    ratio: f32,
    delay: f32,
    /// How far the reading place drifts, in frames.
    span: f32,
    leaving: Option<Leaving>,
    /// The two frames before, both sides together, how sharp the sound is now, and how
    /// sharp it was in each of the last milliseconds: to hear a stroke.
    past: [f32; 2],
    sharp: f32,
    kept: [f32; KEPT],
    /// Where the running millisecond is kept, and how many of its frames went by.
    at: usize,
    frames: f32,
    rest: f32,
    /// A stroke was heard and not answered yet.
    struck: bool,
    /// Frames since the last stroke began.
    age: f32,
}

impl LiveShift {
    /// Allocates all it needs.
    pub(crate) fn new(rate: f32) -> Self {
        let rate = rate.max(8_000.0);
        let length = ((rate * 0.1) as usize).next_power_of_two();
        let mut shift = LiveShift {
            line: vec![[0.0; 2]; length],
            write: 0,
            rate,
            ratio: 1.0,
            delay: 0.0,
            span: 0.0,
            leaving: None,
            past: [0.0; 2],
            sharp: 0.0,
            kept: [0.0; KEPT],
            at: 0,
            frames: 0.0,
            rest: 0.0,
            struck: false,
            age: f32::MAX,
        };
        shift.set_lowest(LOWEST);
        shift.reset();
        shift
    }

    /// The lowest note that can come, in Hz: the deeper, the later the sound.
    pub(crate) fn set_lowest(&mut self, hz: f32) {
        let (least, most) = SPANS;
        self.span = self.rate * (PERIODS / hz.max(1.0)).clamp(least, most);
    }

    pub(crate) fn set_semitones(&mut self, semitones: f32) {
        self.ratio = (semitones / 12.0).exp2();
    }

    /// How many frames late it is on the average.
    pub(crate) fn latency(&self) -> usize {
        (self.rate * NEAREST + MIDDLE * self.span) as usize
    }

    pub(crate) fn reset(&mut self) {
        self.line.fill([0.0; 2]);
        self.delay = self.latency() as f32;
        self.leaving = None;
        self.past = [0.0; 2];
        self.sharp = 0.0;
        self.kept = [0.0; KEPT];
        self.frames = 0.0;
        self.rest = 0.0;
        self.struck = false;
        self.age = f32::MAX;
    }

    /// The frame written `back` frames ago (1: the newest).
    fn frame(&self, back: usize) -> [f32; 2] {
        let mask = self.line.len().wrapping_sub(1);
        let at = self.write.wrapping_sub(back.max(1)) & mask;
        self.line.get(at).copied().unwrap_or_default()
    }

    /// Both sides together, `back` frames ago.
    fn mid(&self, back: i32) -> f32 {
        let [left, right] = self.frame(usize::try_from(back).unwrap_or(1));
        left + right
    }

    /// The sound `delay` frames ago, between the frames.
    fn read(&self, delay: f32) -> [f32; 2] {
        let delay = delay.max(2.0);
        let whole = delay as usize;
        let part = 1.0 - delay.fract();
        let a = self.frame(whole.saturating_add(2));
        let b = self.frame(whole.saturating_add(1));
        let c = self.frame(whole);
        let d = self.frame(whole.saturating_sub(1));
        let mut out = [0.0; 2];
        for (out, (((a, b), c), d)) in out.iter_mut().zip(a.iter().zip(b).zip(c).zip(d)) {
            let one = 0.5 * (c - a);
            let two = a - 2.5 * b + 2.0 * c - 0.5 * d;
            let three = 0.5 * (d - a) + 1.5 * (b - c);
            *out = ((three * part + two) * part + one) * part + b;
        }
        out
    }

    /// How alike the sound is around `here` and `there` frames ago (-1 to 1), by every
    /// `step`th frame.
    fn alike(&self, here: i32, there: i32, step: usize) -> f32 {
        let window = (self.rate * WINDOW).max(0.5 * self.span) as i32;
        let ahead = here.min(there).saturating_sub(1).clamp(0, window / 2);
        let (mut both, mut one, mut other) = (0.0_f32, 1e-9_f32, 1e-9_f32);
        for back in (ahead.saturating_neg()..window).step_by(step) {
            let x = self.mid(here.saturating_add(back));
            let y = self.mid(there.saturating_add(back));
            both += x * y;
            one += x * x;
            other += y * y;
        }
        both / (one * other).sqrt()
    }

    /// Jumps to the place from `near` to `far` frames behind that is most like this one.
    fn jump(&mut self, near: f32, far: f32, fade: f32) {
        let here = self.delay.round() as i32;
        let (first, last) = (near.ceil() as i32, far.max(near + 1.0) as i32);
        // As many places and frames are compared at every sample rate.
        let coarse = ((self.rate / 48_000.0).round() as usize).max(1);
        let mut best = (first, f32::MIN);
        for there in (first..=last).step_by(coarse.saturating_mul(2)) {
            let far = (there.saturating_sub(first)) as f32 / self.span;
            let alike = self.alike(here, there, coarse.saturating_mul(4)) - NEARER * far;
            if alike > best.1 {
                best = (there, alike);
            }
        }
        let around = i32::try_from(coarse.saturating_mul(2)).unwrap_or(2);
        let mut fine = (best.0, f32::MIN);
        let from = best.0.saturating_sub(around).max(first);
        for there in from..=best.0.saturating_add(around) {
            let alike = self.alike(here, there, coarse);
            if alike > fine.1 {
                fine = (there, alike);
            }
        }
        // Between the frames: the top of the curve through the best and its neighbours.
        let less = self.alike(here, fine.0.saturating_sub(1), coarse);
        let more = self.alike(here, fine.0.saturating_add(1), coarse);
        let bend = less - 2.0 * fine.1 + more;
        let part = if bend.abs() > 1e-9 {
            (0.5 * (less - more) / bend).clamp(-0.5, 0.5)
        } else {
            0.0
        };
        self.leaving = Some(Leaving {
            delay: self.delay,
            at: 0.0,
            alike: fine.1.clamp(0.0, 1.0),
            fade: self.rate * fade,
        });
        self.delay = (fine.0 as f32 + part + self.delay - self.delay.round()).max(near);
    }

    /// How sharp the sound was at most over the last period of the lowest note: every
    /// period of a ringing note has an edge of its own.
    fn before(&self) -> f32 {
        let period = (1_000.0 * self.span / self.rate) as usize;
        let newest = self.at.saturating_add(KEPT);
        (LATEST..=period.saturating_add(LATEST))
            .filter_map(|back| self.kept.get(newest.saturating_sub(back) % KEPT))
            .fold(0.0, |most, kept| most.max(*kept))
    }

    /// Listens for a stroke: the sound gets sharp at once, whatever still rings.
    fn listen(&mut self, input: [f32; 2]) {
        let [left, right] = input;
        let now = left + right;
        let [last, older] = self.past;
        self.past = [now, last];
        let per_frame = 48_000.0 / self.rate;
        // The bend of the wave, the same at every sample rate.
        let sharp = (now - 2.0 * last + older).abs() / (per_frame * per_frame);
        self.sharp += (sharp - self.sharp) * (0.04 * per_frame).min(1.0);
        self.frames += 1.0;
        if self.frames * 1_000.0 >= self.rate {
            self.frames = 0.0;
            self.at = self.at.saturating_add(1);
            if self.at >= KEPT {
                self.at = 0;
            }
            if let Some(kept) = self.kept.get_mut(self.at) {
                *kept = 0.0;
            }
        }
        if let Some(kept) = self.kept.get_mut(self.at) {
            *kept = kept.max(self.sharp);
        }
        self.rest = (self.rest - 1.0).max(0.0);
        self.age += 1.0;
        if self.rest == 0.0 && self.sharp > 1e-4 && self.sharp > SHARPER * self.before() {
            self.rest = self.rate * STROKE_REST;
            self.struck = true;
            // It is heard a moment after it began.
            self.age = self.rate * NEAREST;
        }
    }

    /// One frame. No allocation.
    pub(crate) fn process(&mut self, input: [f32; 2]) -> [f32; 2] {
        if let Some(slot) = self.line.get_mut(self.write) {
            *slot = input;
        }
        self.write = self.write.wrapping_add(1) & self.line.len().wrapping_sub(1);
        self.listen(input);
        let fade = self.rate * FADE;
        let drift = 1.0 - self.ratio;
        self.delay += drift;
        if let Some(leaving) = &mut self.leaving {
            leaving.delay += drift;
            leaving.at += 1.0;
            if leaving.at >= leaving.fade {
                self.leaving = None;
            }
        }
        if self.leaving.is_none() {
            // Reading faster than writing, the place left must not run into the front.
            let near = self.rate * NEAREST + (-drift).max(0.0) * fade;
            let far = near + self.span;
            let shortest = self.rate * SHORTEST;
            let front = near + 0.25 * self.span;
            let struck = std::mem::take(&mut self.struck);
            if struck && drift < 0.0 {
                // Some way ahead of it, so that it is over before the next jump back.
                self.jump(0.5 * (near + front), front, STROKE_FADE);
            } else if struck && self.delay > front {
                self.jump(near, front, STROKE_FADE);
            } else if drift > 0.0 && self.delay >= far {
                self.jump(near, far - shortest, FADE);
            } else if drift < 0.0 && self.delay <= near {
                // Not back before a stroke that was just played: it would be heard twice.
                let since = (self.age - 2.0 * self.rate * NEAREST).max(near + 2.0 * shortest);
                self.jump(near + shortest, far.min(since), FADE);
            }
        }
        let new = self.read(self.delay);
        let Some(Leaving {
            delay,
            at,
            alike,
            fade,
        }) = self.leaving
        else {
            return new;
        };
        let old = self.read(delay);
        let share = 0.5 - 0.5 * (std::f32::consts::PI * (at + 0.5) / fade).cos();
        let rest = 1.0 - share;
        // As loud halfway as before and after, however alike the two are.
        let gain = 1.0 / (share * share + rest * rest + 2.0 * alike * share * rest).sqrt();
        let mut out = new;
        for (out, old) in out.iter_mut().zip(old) {
            *out = (*out * share + old * rest) * gain;
        }
        out
    }
}
