//! A block whose sound is made outside this crate: a plugin (M24, design note
//! `docs/milestones/m24-design-plugin-hosting.md`). The chain only knows these two small traits;
//! what is behind them (a plugin in this process, later one in a host process) is the caller's, so
//! this crate stays pure and builds for wasm.

use std::fmt;
use std::sync::Arc;

/// Where the song is, for a block that follows it (a plugin's synced delay): its tempo,
/// whether it plays, its position and its bar, in quarter notes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Transport {
    /// Quarter notes per minute, as played (with the playback speed).
    pub bpm: f32,
    pub playing: bool,
    /// The position, in quarter notes from the song's start.
    pub beats: f64,
    /// Where the bar playing began (quarter notes) and its number (0 the first).
    pub bar_start: f64,
    pub bar: u32,
    /// Its time signature.
    pub numerator: u8,
    pub denominator: u16,
    /// The frames the sound device asks for at once ([`ExternalBlock::set_asked`]).
    pub asked: usize,
}

impl Default for Transport {
    fn default() -> Self {
        Self {
            bpm: 120.0,
            playing: false,
            beats: 0.0,
            bar_start: 0.0,
            bar: 0,
            numerator: 4,
            denominator: 4,
            asked: 0,
        }
    }
}

/// One running instance of an external block, in one chain.
pub trait ExternalBlock: Send {
    /// Runs `left` and `right` (equally long, stereo) through the block, in place. Called
    /// on the audio thread: must not allocate, wait on locks or panic.
    fn process(&mut self, left: &mut [f32], right: &mut [f32]);

    /// Forgets the sound so far (a stop, a jump): no tail rings on.
    fn reset(&mut self);

    /// How many frames late its sound comes out (the mixer delays the other tracks by as
    /// much, so they stay together).
    fn latency(&self) -> u32 {
        0
    }

    /// Rendering offline (an export, faster than real time): the block may wait for its
    /// sound instead of dropping what is not ready in time.
    fn set_offline(&mut self, _offline: bool) {}

    /// How many frames the sound device asks for at once (0: not known): a block whose sound
    /// is made elsewhere must be at least that late, or it is not back in time.
    fn set_asked(&mut self, _frames: usize) {}

    /// Where the song is from the next block on (called before each block is processed).
    fn set_transport(&mut self, _transport: Transport) {}
}

/// What makes the instances of an external block: one per chain it is placed in.
pub trait ExternalSource: Send + Sync {
    /// Identifies what the block is (its plugin and settings): two sources with the same
    /// key are the same block, and a chain need not be made again for it.
    fn key(&self) -> &str;

    /// A new instance for a chain at `sample_rate`. Called off the audio thread; may
    /// allocate and wait. `None` if it cannot be made (the place then stays silent-free:
    /// the sound passes unchanged).
    fn instance(&self, sample_rate: u32) -> Option<Box<dyn ExternalBlock>>;
}

/// An external block in a [`crate::ChainSpec`].
#[derive(Clone)]
pub struct External(pub Arc<dyn ExternalSource>);

impl fmt::Debug for External {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("External").field(&self.0.key()).finish()
    }
}

impl PartialEq for External {
    fn eq(&self, other: &Self) -> bool {
        self.0.key() == other.0.key()
    }
}

/// The longest latency (frames) the dry sound waits for when a block is blended with it;
/// a block later than this is blended a little early.
const MAX_DRY_DELAY: usize = 16_384;

/// How many frames go through the block at a time while it is blended with the dry sound
/// (its dry copy waits on the stack).
const MIX_CHUNK: usize = 256;

/// `index` wrapped around a ring of `room` places (0 for an empty ring).
fn wrap(index: usize, room: usize) -> usize {
    index.checked_rem(room).unwrap_or(0)
}

/// A running instance inside a chain, and its dry sound: the input of the last
/// `MAX_DRY_DELAY + MIX_CHUNK` frames, so the dry sound can be delayed by the block's
/// latency and blended with what comes out of it in step.
pub(crate) struct Instance {
    pub(crate) block: Box<dyn ExternalBlock>,
    dry: [Vec<f32>; 2],
    /// Where the next input frame is written in `dry`.
    at: usize,
}

impl Instance {
    /// An instance of `block`: its dry sound's room is made here, off the audio thread.
    pub(crate) fn new(block: Box<dyn ExternalBlock>) -> Self {
        let room = MAX_DRY_DELAY.saturating_add(MIX_CHUNK);
        Instance {
            block,
            dry: [vec![0.0; room], vec![0.0; room]],
            at: 0,
        }
    }

    /// Runs `left` and `right` through the block, blended with the dry sound: `mix` 1 is
    /// only the block (the default), 0 only the dry sound, delayed as late as the block's
    /// so the two stay together. No allocation.
    pub(crate) fn process(&mut self, left: &mut [f32], right: &mut [f32], mix: f32) {
        let mix = if mix.is_finite() {
            mix.clamp(0.0, 1.0)
        } else {
            1.0
        };
        if mix >= 1.0 {
            // Only the block: its whole buffer at once, the dry sound kept for when the mix
            // is turned down (else the dry side would start with stale sound).
            self.remember(left, right);
            self.block.process(left, right);
            return;
        }
        for (left, right) in left.chunks_mut(MIX_CHUNK).zip(right.chunks_mut(MIX_CHUNK)) {
            let start = self.at;
            self.remember(left, right);
            self.block.process(left, right);
            let room = self.dry[0].len();
            let delay = usize::try_from(self.block.latency())
                .unwrap_or(usize::MAX)
                .min(MAX_DRY_DELAY);
            // The dry frame that went in `delay` frames before each one that comes out.
            let mut from = wrap(start.saturating_add(room).saturating_sub(delay), room);
            for (l, r) in left.iter_mut().zip(right.iter_mut()) {
                let dry_l = self.dry[0].get(from).copied().unwrap_or(0.0);
                let dry_r = self.dry[1].get(from).copied().unwrap_or(0.0);
                *l = *l * mix + dry_l * (1.0 - mix);
                *r = *r * mix + dry_r * (1.0 - mix);
                from = wrap(from.saturating_add(1), room);
            }
        }
    }

    /// Writes `left` and `right` into the dry sound's ring.
    fn remember(&mut self, left: &[f32], right: &[f32]) {
        let room = self.dry[0].len();
        let [dry_l, dry_r] = &mut self.dry;
        for (l, r) in left.iter().zip(right) {
            if let Some(slot) = dry_l.get_mut(self.at) {
                *slot = *l;
            }
            if let Some(slot) = dry_r.get_mut(self.at) {
                *slot = *r;
            }
            self.at = wrap(self.at.saturating_add(1), room);
        }
    }

    /// Forgets the sound so far, the block's and the dry sound's.
    pub(crate) fn reset(&mut self) {
        self.block.reset();
        for side in &mut self.dry {
            side.fill(0.0);
        }
    }
}

impl fmt::Debug for Instance {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Instance")
    }
}
