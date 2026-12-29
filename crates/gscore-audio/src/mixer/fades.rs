//! What a muted or soloed-away track leaves behind goes away quickly, without a click: its
//! notes that still ring in the synthesizer, and after a solo the buses' tails.
use super::BLOCK;

/// How long the fades take, in seconds.
const FADE_SECONDS: f32 = 0.02;

/// [`FADE_SECONDS`] in frames.
pub(super) fn frames(rate: u32) -> usize {
    ((rate as f32 * FADE_SECONDS) as usize).max(1)
}

/// The share of a fade out left at frame `at` of `length`.
fn down(at: usize, length: usize) -> f32 {
    1.0 - at.min(length) as f32 / length.max(1) as f32
}

/// A channel whose track left the sequence.
#[derive(Debug, Clone, Copy)]
pub(super) enum Leaving {
    /// Nothing leaves.
    No,
    /// Its sound fades out, from `gain` (left and right: its fader and pan).
    Fading { at: usize, gain: [f32; 2] },
}

impl Leaving {
    /// Adds the channel's block `from` to the mix, faded if its track left.
    pub(super) fn add(
        &mut self,
        from: &[[f32; BLOCK]; 2],
        left: &mut [f32],
        right: &mut [f32],
        length: usize,
    ) {
        let [from_left, from_right] = from;
        let Leaving::Fading { at, gain } = self else {
            super::add(left, from_left);
            super::add(right, from_right);
            return;
        };
        let out = left.iter_mut().zip(right.iter_mut());
        for ((l, r), (x, y)) in out.zip(from_left.iter().zip(from_right)) {
            let fade = down(*at, length);
            *l += x * gain[0] * fade;
            *r += y * gain[1] * fade;
            *at = at.saturating_add(1);
        }
    }

    /// Whether the fade is over (said once).
    pub(super) fn take_done(&mut self, length: usize) -> bool {
        let done = matches!(self, Leaving::Fading { at, .. } if *at >= length);
        if done {
            *self = Leaving::No;
        }
        done
    }
}

/// A bus whose tail goes away: it fades out, is emptied, and fades in again.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Hush {
    /// It plays as usual.
    No,
    /// Fading out, so many frames in.
    Down(usize),
    /// Delay compensation keeps the bus silent before the fade starts.
    Up { waited: usize, at: usize },
}

impl Hush {
    /// Starts the fade out, from the level it is at.
    pub(super) fn start(&mut self, length: usize) {
        *self = match *self {
            Hush::No => Hush::Down(0),
            Hush::Down(at) => Hush::Down(at),
            Hush::Up { at, .. } => Hush::Down(length.saturating_sub(at)),
        };
    }

    /// Whether it is faded out and must be emptied.
    pub(super) fn faded(self, length: usize) -> bool {
        matches!(self, Hush::Down(at) if at >= length)
    }

    /// Applies the fade to a block of the bus's output; it stays silent for `late` frames
    /// after it was emptied.
    pub(super) fn apply(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        length: usize,
        late: usize,
    ) {
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let gain = match self {
                Hush::No => return,
                Hush::Down(at) => {
                    let gain = down(*at, length);
                    *at = at.saturating_add(1);
                    gain
                }
                Hush::Up { waited, at } if *at == 0 && *waited < late => {
                    *waited = waited.saturating_add(1);
                    0.0
                }
                Hush::Up { at, .. } => {
                    let gain = 1.0 - down(*at, length);
                    *at = at.saturating_add(1);
                    gain
                }
            };
            *l *= gain;
            *r *= gain;
            if gain >= 1.0 && matches!(self, Hush::Up { .. }) {
                *self = Hush::No;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn another_solo_during_plugin_latency_never_brings_back_the_old_tail() {
        for (elapsed, expected) in [(6, 0.0), (12, 0.0), (14, 0.25)] {
            let mut hush = Hush::Up { waited: 0, at: 0 };
            let mut left = vec![1.0; elapsed];
            let mut right = left.clone();
            hush.apply(&mut left, &mut right, 8, 12);
            hush.start(8);
            let mut tail = [1.0; 8];
            hush.apply(&mut tail, &mut [1.0; 8], 8, 12);
            assert_eq!(tail.first(), Some(&expected), "after {elapsed} frames");
            assert!(tail.windows(2).all(|pair| pair.first() >= pair.last()));
            assert!(hush.faded(8));
        }
    }
}
