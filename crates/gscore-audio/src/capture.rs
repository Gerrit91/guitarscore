//! Mono capture from interleaved samples. One writer and independent reader cursors.
//! Construction allocates. Neither side waits for the other or allocates thereafter.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering::SeqCst};

use crate::BLOCK;
use gscore_play::PlayError;

/// Upper bound on the work to mix a single frame.
pub const MAX_CHANNELS: u16 = 64;
/// Largest callback accepted, in frames.
pub const MAX_FRAMES: u32 = 8192;
const BLOCKS: usize = 128;
type Samples = [f32; BLOCK];

struct Ring {
    blocks: Box<[[AtomicU32; BLOCK]]>,
    started: AtomicUsize,
    finished: AtomicUsize,
}

/// Capture callback's end. Partial blocks carry over to the next callback.
pub struct Capture {
    ring: Arc<Ring>,
    channels: u16,
    channel: Option<usize>,
    partial: Samples,
    filled: usize,
}

/// Consumer of complete mono blocks, starting at the oldest available block.
pub struct CaptureReader {
    ring: Arc<Ring>,
    next: usize,
    dropped: usize,
    underruns: usize,
}

/// Prepare a capture stream. Select a one-based channel, or zero to average all
/// channels. Reject missing channels instead of silently switching inputs.
pub fn prepare(channels: u16, selected: u16) -> Result<(Capture, CaptureReader), PlayError> {
    if !(1..=MAX_CHANNELS).contains(&channels) || selected > channels {
        return Err(PlayError::Device(format!(
            "Cannot use input channel {selected} with {channels} channels. Check the input configuration."
        )));
    }
    let ring = Arc::new(Ring {
        blocks: (0..BLOCKS)
            .map(|_| std::array::from_fn(|_| AtomicU32::new(0)))
            .collect(),
        started: AtomicUsize::new(0),
        finished: AtomicUsize::new(0),
    });
    Ok((
        Capture {
            ring: Arc::clone(&ring),
            channels,
            channel: selected.checked_sub(1).map(usize::from),
            partial: [0.0; BLOCK],
            filled: 0,
        },
        CaptureReader {
            ring,
            next: 0,
            dropped: 0,
            underruns: 0,
        },
    ))
}

fn clean(sample: f32) -> f32 {
    if sample.is_finite() {
        sample.clamp(-1.0, 1.0)
    } else {
        0.0
    }
}

// Keep captured audio out of diagnostics.
impl std::fmt::Debug for Capture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Capture")
            .field("channels", &self.channels)
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for CaptureReader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CaptureReader")
            .field("dropped", &self.dropped)
            .field("underruns", &self.underruns)
            .finish_non_exhaustive()
    }
}

impl Capture {
    /// Accept complete interleaved frames and return their mono peak (0–1).
    /// A malformed or oversized callback returns `None` without changing the ring.
    pub fn push(&mut self, input: &[f32]) -> Option<f32> {
        self.push_converted(input, |x| x)
    }

    pub(crate) fn push_converted<T: Copy>(
        &mut self,
        input: &[T],
        convert: impl Fn(T) -> f32,
    ) -> Option<f32> {
        let width = usize::from(self.channels);
        let frames = input.len().checked_div(width)?;
        if frames > MAX_FRAMES as usize || !input.len().is_multiple_of(width) {
            return None;
        }
        let mut peak = 0.0_f32;
        for frame in input.chunks_exact(width) {
            let mono = match self.channel {
                Some(i) => clean(convert(*frame.get(i)?)),
                None => {
                    frame.iter().copied().map(&convert).map(clean).sum::<f32>()
                        / f32::from(self.channels)
                }
            };
            peak = peak.max(mono.abs());
            *self.partial.get_mut(self.filled)? = mono;
            self.filled = self.filled.saturating_add(1);
            if self.filled == BLOCK {
                let index = self.ring.finished.load(SeqCst);
                let slot = self.ring.blocks.get(index % BLOCKS)?;
                let end = index.wrapping_add(1);
                // Bracket the copy so a reader can detect a concurrent overwrite.
                // All samples and both counters participate in the same total order.
                self.ring.started.store(end, SeqCst);
                for (dest, sample) in slot.iter().zip(&self.partial) {
                    dest.store(sample.to_bits(), SeqCst);
                }
                self.ring.finished.store(end, SeqCst);
                self.filled = 0;
            }
        }
        Some(peak)
    }
}

impl CaptureReader {
    /// Begin a new monitor at the live edge. Never replay pre-unmute audio.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn live(&self) -> Self {
        Self {
            ring: Arc::clone(&self.ring),
            next: self.ring.finished.load(SeqCst),
            dropped: 0,
            underruns: 0,
        }
    }

    /// Poll from an analysis worker without adding silence between callbacks.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn poll(&mut self) -> Option<Samples> {
        (self.next != self.ring.finished.load(SeqCst)).then(|| self.read())
    }

    /// Complete blocks written and not read yet.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn pending(&self) -> usize {
        self.ring
            .finished
            .load(SeqCst)
            .wrapping_sub(self.next)
            .min(BLOCKS)
    }

    /// Skips `blocks` of the pending ones (a monitor sheds latency that built up).
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn skip(&mut self, blocks: usize) {
        self.next = self.next.wrapping_add(blocks.min(self.pending()));
    }

    /// Read a block, returning silence on starvation or an overwrite during the copy.
    pub fn read(&mut self) -> Samples {
        let pending = self.ring.finished.load(SeqCst).wrapping_sub(self.next);
        let lost = pending.saturating_sub(BLOCKS);
        self.dropped = self.dropped.saturating_add(lost);
        self.next = self.next.wrapping_add(lost);
        if pending != 0
            && let Some(slot) = self.ring.blocks.get(self.next % BLOCKS)
        {
            let mut block = [0.0; BLOCK];
            for (dest, sample) in block.iter_mut().zip(slot) {
                *dest = f32::from_bits(sample.load(SeqCst));
            }
            // The producer can lap us even mid-copy. Never return a torn block.
            let intact = self.ring.started.load(SeqCst).wrapping_sub(self.next) <= BLOCKS;
            self.next = self.next.wrapping_add(1);
            if intact {
                return block;
            }
            self.dropped = self.dropped.saturating_add(1);
        } else {
            self.underruns = self.underruns.saturating_add(1);
        }
        [0.0; BLOCK]
    }

    /// Blocks lost to overwrite, counted when the reader catches up.
    pub fn dropped(&self) -> usize {
        self.dropped
    }

    /// Reads with no complete block available.
    pub fn underruns(&self) -> usize {
        self.underruns
    }
}

#[cfg(test)]
#[path = "capture_tests.rs"]
mod tests;
