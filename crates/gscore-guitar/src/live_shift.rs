//! A pitch shifter quick enough to play through: the sound is read from a short delay line
//! faster or slower than it is written. The reading place drifts, and when it leaves its
//! span it jumps to where the waveform is most like the one just heard, blended over.
//!
//! It comes out about 10 ms late ([`LiveShift::latency`]), between 1 and some 20 ms from
//! moment to moment, and jumps towards the front when a new note is struck. Single notes and
//! power chords stay clean; a full chord has no place where all its strings repeat, so far
//! shifts of one sound rough. Splitting the sound into bands measured worse, not better.

/// The least the reading place is behind, seconds.
const NEAREST: f32 = 0.001;
/// How far it drifts before it jumps: a little over a period of a low B, seconds.
const SPAN: f32 = 0.017;
/// How long a jump is blended, seconds.
const FADE: f32 = 0.005;
/// How much of the past two places are compared over, seconds.
const WINDOW: f32 = 0.008;
/// How late it is on the average, seconds.
const LATE: f32 = 0.010;
/// How much likeness a place at the far end of the span must have more to be chosen.
const NEARER: f32 = 0.15;
/// The shortest jump, seconds.
const SHORTEST: f32 = 0.002;
/// After a stroke none is looked for, seconds.
const STROKE_REST: f32 = 0.05;

/// A place being left: how far behind it is, how many frames ago the jump was, and how
/// alike the two places are (0 to 1).
#[derive(Clone, Copy)]
struct Leaving {
    delay: f32,
    at: f32,
    alike: f32,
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
    leaving: Option<Leaving>,
    /// The level now and the level before, to hear a stroke.
    level: f32,
    before: f32,
    rest: f32,
}

impl LiveShift {
    /// Allocates all it needs.
    pub(crate) fn new(rate: f32) -> Self {
        let rate = rate.max(8_000.0);
        let length = ((rate * 0.1) as usize).next_power_of_two();
        LiveShift {
            line: vec![[0.0; 2]; length],
            write: 0,
            rate,
            ratio: 1.0,
            delay: rate * LATE,
            leaving: None,
            level: 0.0,
            before: 0.0,
            rest: 0.0,
        }
    }

    pub(crate) fn set_semitones(&mut self, semitones: f32) {
        self.ratio = (semitones / 12.0).exp2();
    }

    /// How many frames late it is on the average.
    pub(crate) fn latency(&self) -> usize {
        (self.rate * LATE) as usize
    }

    pub(crate) fn reset(&mut self) {
        self.line.fill([0.0; 2]);
        self.delay = self.rate * LATE;
        self.leaving = None;
        self.level = 0.0;
        self.before = 0.0;
        self.rest = 0.0;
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
        let window = (self.rate * WINDOW) as i32;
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
    fn jump(&mut self, near: f32, far: f32) {
        let here = self.delay.round() as i32;
        let (first, last) = (near.ceil() as i32, far.max(near + 1.0) as i32);
        // As many places and frames are compared at every sample rate.
        let coarse = ((self.rate / 48_000.0).round() as usize).max(1);
        let mut best = (first, f32::MIN);
        for there in (first..=last).step_by(coarse.saturating_mul(2)) {
            let far = (there.saturating_sub(first)) as f32 / (self.rate * SPAN);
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
        });
        self.delay = (fine.0 as f32 + part + self.delay - self.delay.round()).max(near);
    }

    /// Whether a note is struck now.
    fn struck(&mut self, input: [f32; 2]) -> bool {
        let [left, right] = input;
        let size = left.abs().max(right.abs());
        let per_frame = 48_000.0 / self.rate;
        let speed = if size > self.level { 0.05 } else { 0.002 };
        self.level += (size - self.level) * speed * per_frame;
        self.before += (self.level - self.before) * 0.0004 * per_frame;
        self.rest = (self.rest - 1.0).max(0.0);
        let struck = self.rest == 0.0 && self.level > 2.5 * self.before + 0.01;
        if struck {
            self.rest = self.rate * STROKE_REST;
        }
        struck
    }

    /// One frame. No allocation.
    pub(crate) fn process(&mut self, input: [f32; 2]) -> [f32; 2] {
        if let Some(slot) = self.line.get_mut(self.write) {
            *slot = input;
        }
        self.write = self.write.wrapping_add(1) & self.line.len().wrapping_sub(1);
        let struck = self.struck(input);
        let fade = self.rate * FADE;
        let drift = 1.0 - self.ratio;
        self.delay += drift;
        if let Some(leaving) = &mut self.leaving {
            leaving.delay += drift;
            leaving.at += 1.0;
            if leaving.at >= fade {
                self.leaving = None;
            }
        }
        if self.leaving.is_none() {
            // Reading faster than writing, the place left must not run into the front.
            let near = self.rate * NEAREST + (-drift).max(0.0) * fade;
            let far = near + self.rate * SPAN;
            let shortest = self.rate * SHORTEST;
            let front = near + 0.25 * self.rate * SPAN;
            if struck && self.delay > front {
                self.jump(near, front);
            } else if drift > 0.0 && self.delay >= far {
                self.jump(near, far - shortest);
            } else if drift < 0.0 && self.delay <= near {
                self.jump(near + shortest, far);
            }
        }
        let new = self.read(self.delay);
        let Some(Leaving { delay, at, alike }) = self.leaving else {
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
