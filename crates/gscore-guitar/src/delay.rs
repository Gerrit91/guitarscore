//! The string's delay line: a ring buffer read at a fractional delay with third-order
//! Lagrange interpolation, so the pitch is exact and can glide (bends, slides, vibrato)
//! without steps.

/// A ring buffer of samples. Its length is a power of two, fixed when it is made.
#[derive(Debug, Clone)]
pub(crate) struct DelayLine {
    buffer: Vec<f32>,
    mask: usize,
    /// Where the next sample goes.
    write: usize,
}

/// A read position of a [`DelayLine`] and its interpolation weights.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Taps {
    back: usize,
    weights: [f32; 4],
}

/// Two adjacent samples and their mix, relative to the moving write head.
#[derive(Debug, Clone, Copy)]
pub(crate) struct LinearTaps {
    back: usize,
    fraction: f32,
}

/// The shortest delay [`DelayLine::read`] handles: the interpolator needs one sample after
/// the read position and two before it.
pub(crate) const MIN_DELAY: f32 = 2.0;

impl DelayLine {
    /// A line holding at least `samples` of history (plus room for the interpolator).
    pub(crate) fn new(samples: usize) -> Self {
        let length = samples.saturating_add(8).next_power_of_two();
        DelayLine {
            buffer: crate::convolver::touched(length, 0.0, 1.0),
            mask: length.saturating_sub(1),
            write: 0,
        }
    }

    /// The longest delay that can be read.
    pub(crate) fn max_delay(&self) -> f32 {
        self.buffer.len().saturating_sub(4) as f32
    }

    /// Appends `sample` as the newest.
    pub(crate) fn push(&mut self, sample: f32) {
        if let Some(slot) = self.buffer.get_mut(self.write) {
            *slot = sample;
        }
        self.write = self.write.wrapping_add(1) & self.mask;
    }

    /// The sample `back` places before the next one to be written (1 is the newest).
    fn at(&self, back: usize) -> f32 {
        let index = self.write.wrapping_sub(back) & self.mask;
        self.buffer.get(index).copied().unwrap_or(0.0)
    }

    /// The signal `delay` samples before the next one to be written, interpolated
    /// (`delay` is clamped to [`MIN_DELAY`] and [`DelayLine::max_delay`]).
    #[inline]
    pub(crate) fn read(&self, delay: f32) -> f32 {
        self.read_at(&self.taps(delay))
    }

    /// Where and how [`DelayLine::read`] reads at `delay`: worked out once for a delay that
    /// holds (the string's pitch between bends), read with [`DelayLine::read_at`].
    #[inline]
    pub(crate) fn taps(&self, delay: f32) -> Taps {
        let delay = if delay.is_finite() {
            delay.clamp(MIN_DELAY, self.max_delay())
        } else {
            MIN_DELAY
        };
        // The delay is at least `MIN_DELAY`, so truncating is `floor` (which is a library
        // call on x86-64 without SSE4.1, a sixth of a string's time in `cargo xtask bench`).
        let back = delay as usize;
        let fraction = delay - back as f32;
        // Third-order Lagrange weights of four points around the read position; `t` is
        // the position from the first.
        let t = 1.0 + fraction;
        Taps {
            back,
            weights: [
                -(t - 1.0) * (t - 2.0) * (t - 3.0) / 6.0,
                t * (t - 2.0) * (t - 3.0) / 2.0,
                -t * (t - 1.0) * (t - 3.0) / 2.0,
                t * (t - 1.0) * (t - 2.0) / 6.0,
            ],
        }
    }

    /// How loud the interpolation leaves a tone read at `taps` (1 at a whole sample, less
    /// toward half one: the four weights pass the highs least there), for the tone whose
    /// `basis` is `(cos k w, sin k w)` for `k` 0 to 3.
    pub(crate) fn loudness(taps: &Taps, basis: &[(f32, f32); 4]) -> f32 {
        let (mut re, mut im) = (0.0_f32, 0.0_f32);
        for (weight, (cos, sin)) in taps.weights.iter().zip(basis) {
            re += weight * cos;
            im -= weight * sin;
        }
        (re * re + im * im).sqrt()
    }

    /// The signal at `taps`, interpolated.
    #[inline]
    pub(crate) fn read_at(&self, taps: &Taps) -> f32 {
        let back = taps.back;
        let [h0, h1, h2, h3] = taps.weights;
        let p0 = self.at(back.saturating_sub(1));
        let p1 = self.at(back);
        let p2 = self.at(back.saturating_add(1));
        let p3 = self.at(back.saturating_add(2));
        h0 * p0 + h1 * p1 + h2 * p2 + h3 * p3
    }

    /// The signal `delay` samples back like [`DelayLine::read`], interpolated linearly:
    /// cheaper, and a little dull at the top, which a reverb's diffusion does not mind.
    pub(crate) fn read_linear(&self, delay: f32) -> f32 {
        self.read_linear_at(self.linear_taps(delay))
    }

    /// Prepare a linear read once when the delay holds for a block.
    pub(crate) fn linear_taps(&self, delay: f32) -> LinearTaps {
        let delay = if delay.is_finite() {
            delay.clamp(1.0, self.max_delay())
        } else {
            1.0
        };
        let back = delay as usize;
        let fraction = delay - back as f32;
        LinearTaps { back, fraction }
    }

    /// Read at a previously prepared delay as the line advances.
    #[inline]
    pub(crate) fn read_linear_at(&self, taps: LinearTaps) -> f32 {
        let LinearTaps { back, fraction } = taps;
        let a = self.at(back);
        let b = self.at(back.saturating_add(1));
        a + (b - a) * fraction
    }

    /// Scales everything the line holds by `factor` (a hand on the string takes some of
    /// its vibration).
    pub(crate) fn scale(&mut self, factor: f32) {
        for sample in &mut self.buffer {
            *sample *= factor;
        }
    }

    /// Silence throughout.
    pub(crate) fn clear(&mut self) {
        self.buffer.fill(0.0);
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn whole_delays_read_exact_samples_and_fractions_interpolate() {
        let mut line = DelayLine::new(16);
        for value in 0..10 {
            line.push(value as f32);
        }
        // The newest is 9, one back.
        assert!((line.read(2.0) - 8.0).abs() < 1e-6);
        assert!((line.read(5.0) - 5.0).abs() < 1e-6);
        // A straight line is interpolated exactly.
        assert!((line.read(3.5) - 6.5).abs() < 1e-5);
        assert!(line.read(f32::NAN).is_finite());
    }
}
