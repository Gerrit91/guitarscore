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
    /// Emptied so many frames ago.
    Up(usize),
}

impl Hush {
    /// Starts the fade out, from the level it is at.
    pub(super) fn start(&mut self, length: usize) {
        *self = match *self {
            Hush::No => Hush::Down(0),
            Hush::Down(at) => Hush::Down(at),
            Hush::Up(at) => Hush::Down(length.saturating_sub(at)),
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
                Hush::Up(at) => {
                    let gain = 1.0 - down(at.saturating_sub(late), length);
                    *at = at.saturating_add(1);
                    gain
                }
            };
            *l *= gain;
            *r *= gain;
            if gain >= 1.0 && matches!(self, Hush::Up(_)) {
                *self = Hush::No;
            }
        }
    }
}
