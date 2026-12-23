//! Stereo copy of one processing block at a sound's bus send.
use crate::{Chain, chain::Block};

/// Enough for the mixer and live monitor, which run 64 frames at a time.
const CAPACITY: usize = 256;

/// The Sends block passes through its input and keeps a copy for the buses.
#[derive(Debug)]
pub struct SendTap {
    /// Reverb, compressor and chorus. An unset level follows the track.
    pub levels: [Option<u8>; 3],
    /// Latency of the active plugins after this point, in frames.
    pub latency: u32,
    pub(crate) frames: usize,
    samples: [[f32; CAPACITY]; 2],
}

impl Default for SendTap {
    fn default() -> Self {
        Self {
            levels: [None; 3],
            latency: 0,
            frames: 0,
            samples: [[0.0; CAPACITY]; 2],
        }
    }
}

impl SendTap {
    pub(crate) fn capture(&mut self, left: &[f32], right: &[f32]) {
        self.frames = left.len().min(right.len()).min(CAPACITY);
        for (dest, source) in self.samples.iter_mut().zip([left, right]) {
            for (to, &from) in dest.iter_mut().zip(source) {
                *to = if from.is_finite() { from } else { 0.0 };
            }
        }
    }

    /// Stereo samples from the most recent processing block.
    pub fn samples(&mut self) -> (&mut [f32], &mut [f32]) {
        let [left, right] = &mut self.samples;
        (
            left.get_mut(..self.frames).unwrap_or_default(),
            right.get_mut(..self.frames).unwrap_or_default(),
        )
    }
}

impl Chain {
    /// Captured stereo signal before downstream effects. A mixer can delay
    /// it in place to match the chain's output.
    pub fn send_tap(&mut self) -> Option<&mut SendTap> {
        let mut latency = 0u32;
        for (block, settings) in self.blocks.iter_mut().zip(&self.settings).rev() {
            if settings.bypass {
                continue;
            }
            match block {
                Block::External(instance) => {
                    latency = latency.saturating_add(instance.block.latency())
                }
                Block::Sends(tap) if settings.sends.iter().any(Option::is_some) => {
                    tap.levels = settings.sends;
                    tap.latency = latency;
                    return Some(tap);
                }
                _ => {}
            }
        }
        None
    }
}
