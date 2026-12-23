//! A hardware loop (M32): a sound leaves a chain for a physical effect on spare outputs of
//! the audio interface and comes back on its inputs. Design note:
//! `docs/milestones/m32-design-external-sends.md`.
//!
//! To the chain it is an external block, as a plugin is ([`LoopSource`]). Three ends share
//! one buffer in each direction, all made off the audio thread:
//!
//! - the **block** leaves what goes out and picks up what came back ([`LoopSource`]),
//! - the **output stream** writes it to the send's channels, right after the engine
//!   rendered it ([`LoopOutput`], see [`crate::SynthEngine::set_loop_output`]),
//! - the **input stream** hands over what arrives ([`LoopInput`]).
//!
//! The output stream's frames are the loop's clock. The block reads the return a fixed
//! distance behind it, so the delay stays the same while the streams run, also when a chain
//! rests in between. When the return stays away the loop is *down*: nothing is sent, the
//! sound passes unchanged, and it starts again when the input delivers.
//!
//! Nothing here allocates, locks or waits once made.

use std::sync::Arc;
use std::sync::atomic::{AtomicI64, AtomicU32, AtomicU64, Ordering};

use gscore_guitar::{ExternalBlock, ExternalSource};

use crate::BLOCK;

/// Frames of the return kept (0.17 s at 192 kHz).
const RING: usize = 32_768;
/// The furthest the block reads behind the input, in frames: the rest of the ring is room
/// for what the input writes meanwhile.
pub const MAX_MARGIN: u32 = 16_384;
/// The longest delay a loop can have, in frames: what the mixer can make up for.
pub const MAX_LOOP_LATENCY: u32 = 8192;
/// No distance between output and input is set: the loop is down.
const DOWN: i64 = i64::MIN;

/// The channels one direction uses, counted from 1 as interfaces label them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoopChannels {
    Mono(u16),
    Stereo(u16, u16),
}

impl LoopChannels {
    fn all(self) -> impl Iterator<Item = u16> {
        let (first, second) = match self {
            LoopChannels::Mono(channel) => (channel, None),
            LoopChannels::Stereo(left, right) => (left, Some(right)),
        };
        std::iter::once(first).chain(second)
    }
}

/// Where a loop leaves the interface and comes back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoopRoute {
    pub send: LoopChannels,
    /// `None`: nothing comes back (only [`LoopMode::SendOnly`] is heard).
    pub back: Option<LoopChannels>,
}

impl LoopRoute {
    /// Whether an interface with `outputs` and `inputs` channels has this route. Outputs 1
    /// and 2 carry the main mix and are never a send.
    pub fn check(self, outputs: u16, inputs: u16) -> Result<(), String> {
        for channel in self.send.all() {
            if channel < 3 {
                return Err("Outputs 1 and 2 play the main mix. Choose another output.".into());
            }
            if channel > outputs {
                return Err(format!(
                    "Output {channel} is not available: this interface shows {outputs} outputs."
                ));
            }
        }
        for channel in self.back.into_iter().flat_map(LoopChannels::all) {
            if channel == 0 || channel > inputs {
                return Err(format!(
                    "Input {channel} is not available: this interface shows {inputs} inputs."
                ));
            }
        }
        for side in std::iter::once(self.send).chain(self.back) {
            if matches!(side, LoopChannels::Stereo(left, right) if left == right) {
                return Err("Left and right need two different channels.".into());
            }
        }
        Ok(())
    }
}

/// What the block does with the return.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoopMode {
    /// Sends the sound out and passes it on unchanged.
    SendOnly,
    /// The return takes the sound's place. A chain's mix knob below 1 blends it with the
    /// dry sound (Parallel).
    Return,
}

/// Who plays through a loop: a number the caller gives each track and the live monitor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoopUser(pub u32);

/// The send and return levels (linear, 0 to 4), changed while it plays.
#[derive(Debug)]
pub struct LoopLevels {
    send: AtomicU32,
    back: AtomicU32,
}

impl Default for LoopLevels {
    fn default() -> Self {
        Self {
            send: AtomicU32::new(1.0_f32.to_bits()),
            back: AtomicU32::new(1.0_f32.to_bits()),
        }
    }
}

impl LoopLevels {
    pub fn set(&self, send: f32, back: f32) {
        for (slot, level) in [(&self.send, send), (&self.back, back)] {
            let level = if level.is_finite() {
                level.clamp(0.0, 4.0)
            } else {
                0.0
            };
            slot.store(level.to_bits(), Ordering::Relaxed);
        }
    }
}

fn load(sample: &AtomicU32) -> f32 {
    f32::from_bits(sample.load(Ordering::Relaxed))
}

fn clean(sample: f32) -> f32 {
    if sample.is_finite() {
        sample.clamp(-1.0, 1.0)
    } else {
        0.0
    }
}

/// `frame`'s place in the ring.
fn place(frame: u64) -> usize {
    usize::try_from(frame % RING as u64).unwrap_or(0)
}

/// What the three ends share.
struct Shared {
    rate: u32,
    /// Tells loops apart in the blocks' keys.
    serial: u32,
    margin: u32,
    returns: bool,
    /// What the block sends in the block being rendered.
    send: [[AtomicU32; BLOCK]; 2],
    /// Frames the output stream has taken.
    clock: AtomicU64,
    /// The return, by the input stream's frames.
    ring: [Box<[AtomicU32]>; 2],
    /// Frames the input stream has written.
    written: AtomicU64,
    /// The input frame read at output frame 0, or [`DOWN`].
    distance: AtomicI64,
    /// The input must have written this many frames before the loop starts (again).
    resume: AtomicU64,
    /// Measured frames from the send to the return's arrival in the block.
    latency: AtomicU32,
    /// Who has the loop (upper half, user + 1) and in how many instances (lower half).
    claims: AtomicU64,
    /// The newest instance that has played: older ones of the same user are silent.
    playing: AtomicU32,
    instances: AtomicU32,
    /// Frames the return came too late for.
    missed: AtomicU64,
    /// How often output and input were lined up.
    aligned: AtomicU32,
}

impl Shared {
    /// The loop is down until the input has delivered a margin of new sound.
    fn take_down(&self) {
        let from = self.written.load(Ordering::Acquire);
        self.resume.store(
            from.saturating_add(u64::from(self.margin)),
            Ordering::Relaxed,
        );
        self.distance.store(DOWN, Ordering::Relaxed);
    }

    /// The input frame that belongs to output frame `clock`, lining the streams up if the
    /// input has delivered enough. `None` while the loop is down.
    fn read_at(&self, clock: u64) -> Option<u64> {
        let clock = i64::try_from(clock).ok()?;
        let distance = self.distance.load(Ordering::Relaxed);
        if distance != DOWN {
            return u64::try_from(clock.saturating_add(distance)).ok();
        }
        let written = self.written.load(Ordering::Acquire);
        if written < self.resume.load(Ordering::Relaxed) {
            return None;
        }
        let from = written.checked_sub(u64::from(self.margin))?;
        self.distance.store(
            i64::try_from(from).ok()?.saturating_sub(clock),
            Ordering::Relaxed,
        );
        self.aligned.fetch_add(1, Ordering::Relaxed);
        Some(from)
    }

    fn down(&self) -> bool {
        self.distance.load(Ordering::Relaxed) == DOWN
    }

    /// Gives `user` one more instance, unless somebody else has the loop.
    fn claim(&self, user: LoopUser) -> bool {
        let owner = u64::from(user.0).saturating_add(1) << 32;
        self.claims
            .try_update(Ordering::AcqRel, Ordering::Acquire, |claims| {
                let free = claims & 0xffff_ffff == 0;
                (free || claims >> 32 == owner >> 32).then(|| {
                    if free {
                        owner | 1
                    } else {
                        claims.saturating_add(1)
                    }
                })
            })
            .is_ok()
    }

    fn release(&self) {
        let _ = self
            .claims
            .try_update(Ordering::AcqRel, Ordering::Acquire, |claims| {
                Some(if claims & 0xffff_ffff <= 1 {
                    0
                } else {
                    claims.saturating_sub(1)
                })
            });
    }
}

/// One loop through the interface. Clones are the same loop.
#[derive(Clone)]
pub struct HardwareLoop {
    shared: Arc<Shared>,
}

impl std::fmt::Debug for HardwareLoop {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HardwareLoop")
            .field("rate", &self.shared.rate)
            .field("user", &self.user())
            .field("down", &self.is_down())
            .finish_non_exhaustive()
    }
}

impl HardwareLoop {
    /// A loop for streams at `rate`, and the ends its two streams take. `margin` is how far
    /// the block reads behind the input, in frames: at least one output buffer plus one input
    /// buffer, since each arrives at once. The route must have passed [`LoopRoute::check`].
    pub fn new(rate: u32, route: LoopRoute, margin: u32) -> (Self, LoopOutput, LoopInput) {
        static SERIAL: AtomicU32 = AtomicU32::new(0);
        let zeros = |frames: usize| (0..frames).map(|_| AtomicU32::new(0)).collect();
        let margin = margin.clamp(BLOCK as u32, MAX_MARGIN);
        let shared = Arc::new(Shared {
            rate,
            serial: SERIAL.fetch_add(1, Ordering::Relaxed),
            margin,
            returns: route.back.is_some(),
            send: std::array::from_fn(|_| std::array::from_fn(|_| AtomicU32::new(0))),
            clock: AtomicU64::new(0),
            ring: [zeros(RING), zeros(RING)],
            written: AtomicU64::new(0),
            distance: AtomicI64::new(DOWN),
            resume: AtomicU64::new(u64::from(margin)),
            latency: AtomicU32::new(0),
            claims: AtomicU64::new(0),
            playing: AtomicU32::new(0),
            instances: AtomicU32::new(0),
            missed: AtomicU64::new(0),
            aligned: AtomicU32::new(0),
        });
        (
            Self {
                shared: Arc::clone(&shared),
            },
            LoopOutput {
                shared: Arc::clone(&shared),
                channels: route.send,
                block: [[0.0; BLOCK]; 2],
            },
            LoopInput {
                shared,
                channels: route.back,
            },
        )
    }

    /// The block for `user`'s chain.
    pub fn source(&self, user: LoopUser, mode: LoopMode, levels: Arc<LoopLevels>) -> LoopSource {
        LoopSource {
            key: format!("loop {} {} {mode:?}", self.shared.serial, user.0),
            shared: Arc::clone(&self.shared),
            user,
            mode,
            levels,
        }
    }

    /// Who has the loop now.
    pub fn user(&self) -> Option<LoopUser> {
        u32::try_from(self.shared.claims.load(Ordering::Acquire) >> 32)
            .ok()?
            .checked_sub(1)
            .map(LoopUser)
    }

    /// Nothing comes back: the sound passes without the effect.
    pub fn is_down(&self) -> bool {
        self.shared.down()
    }

    /// Frames of the return that came too late and were silent.
    pub fn missed(&self) -> u64 {
        self.shared.missed.load(Ordering::Relaxed)
    }

    /// How often the streams were lined up. A measured latency holds for one of them.
    pub fn alignments(&self) -> u32 {
        self.shared.aligned.load(Ordering::Relaxed)
    }

    /// The measured delay from the send to the return, in frames, which the mixer and the dry
    /// sound wait for (at most [`MAX_LOOP_LATENCY`]).
    pub fn set_latency(&self, frames: u32) {
        self.shared
            .latency
            .store(frames.min(MAX_LOOP_LATENCY), Ordering::Relaxed);
    }

    /// Lines the streams up again (a stream dropped sound, so the distance is wrong).
    pub fn realign(&self) {
        self.shared.take_down();
    }
}

/// The output stream's end.
pub struct LoopOutput {
    shared: Arc<Shared>,
    channels: LoopChannels,
    block: [[f32; BLOCK]; 2],
}

impl std::fmt::Debug for LoopOutput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LoopOutput")
            .field("channels", &self.channels)
            .finish_non_exhaustive()
    }
}

impl LoopOutput {
    /// Takes what the chains sent while the last `frames` were rendered (at most [`BLOCK`])
    /// and moves the loop's clock on. A chain that did not run sent silence.
    pub fn take(&mut self, frames: usize) {
        for (block, send) in self.block.iter_mut().zip(&self.shared.send) {
            for (sample, sent) in block.iter_mut().zip(send) {
                *sample = f32::from_bits(sent.swap(0, Ordering::Relaxed));
            }
        }
        self.shared
            .clock
            .fetch_add(frames as u64, Ordering::Relaxed);
    }

    /// What output `channel` (from 1) plays at frame `at` of the block taken: silence on
    /// every channel but the send's.
    pub fn sample(&self, at: usize, channel: usize) -> f32 {
        let [left, right] = &self.block;
        let side = |side: &[f32; BLOCK]| side.get(at).copied().unwrap_or(0.0);
        match self.channels {
            LoopChannels::Mono(only) if usize::from(only) == channel => {
                0.5 * (side(left) + side(right))
            }
            LoopChannels::Stereo(first, _) if usize::from(first) == channel => side(left),
            LoopChannels::Stereo(_, second) if usize::from(second) == channel => side(right),
            _ => 0.0,
        }
    }
}

/// The input stream's end.
pub struct LoopInput {
    shared: Arc<Shared>,
    channels: Option<LoopChannels>,
}

impl std::fmt::Debug for LoopInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LoopInput")
            .field("channels", &self.channels)
            .finish_non_exhaustive()
    }
}

impl LoopInput {
    /// Hands over one callback's frames of `width` interleaved channels. Returns whether they
    /// were taken: not if a return channel is missing or the buffer is not whole frames.
    pub fn push<T: Copy>(&mut self, input: &[T], width: usize, convert: impl Fn(T) -> f32) -> bool {
        let Some(channels) = self.channels else {
            return true;
        };
        if width == 0
            || !input.len().is_multiple_of(width)
            || channels.all().any(|c| c == 0 || usize::from(c) > width)
        {
            return false;
        }
        let (left, right) = match channels {
            LoopChannels::Mono(only) => (only, only),
            LoopChannels::Stereo(left, right) => (left, right),
        };
        let mut at = self.shared.written.load(Ordering::Relaxed);
        for frame in input.chunks_exact(width) {
            for (ring, channel) in self.shared.ring.iter().zip([left, right]) {
                let sample = frame
                    .get(usize::from(channel).saturating_sub(1))
                    .map_or(0.0, |&sample| clean(convert(sample)));
                if let Some(slot) = ring.get(place(at)) {
                    slot.store(sample.to_bits(), Ordering::Relaxed);
                }
            }
            at = at.saturating_add(1);
        }
        self.shared.written.store(at, Ordering::Release);
        true
    }
}

/// A loop as a chain's block.
pub struct LoopSource {
    key: String,
    shared: Arc<Shared>,
    user: LoopUser,
    mode: LoopMode,
    levels: Arc<LoopLevels>,
}

impl std::fmt::Debug for LoopSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("LoopSource").field(&self.key).finish()
    }
}

impl ExternalSource for LoopSource {
    fn key(&self) -> &str {
        &self.key
    }

    /// `None` when another user has the loop, or the streams run at another rate. A chain
    /// that is prepared again gets its next instance while the old one still plays.
    fn instance(&self, sample_rate: u32) -> Option<Box<dyn ExternalBlock>> {
        if sample_rate != self.shared.rate
            || (self.mode == LoopMode::Return && !self.shared.returns)
            || !self.shared.claim(self.user)
        {
            return None;
        }
        Some(Box::new(LoopBlock {
            number: self
                .shared
                .instances
                .fetch_add(1, Ordering::Relaxed)
                .saturating_add(1),
            shared: Arc::clone(&self.shared),
            mode: self.mode,
            levels: Arc::clone(&self.levels),
            offline: false,
            silent_until: 0,
            starved: 0,
        }))
    }
}

/// One running instance.
struct LoopBlock {
    shared: Arc<Shared>,
    /// Counts the loop's instances: the newest one that played has the loop.
    number: u32,
    mode: LoopMode,
    levels: Arc<LoopLevels>,
    offline: bool,
    /// After a reset: the output frame up to which the return is still old sound.
    silent_until: u64,
    /// Frames in a row the return came too late for.
    starved: u32,
}

impl Drop for LoopBlock {
    fn drop(&mut self) {
        self.shared.release();
    }
}

impl LoopBlock {
    fn send(&self, left: &[f32], right: &[f32]) {
        let level = load(&self.levels.send);
        for (sent, side) in self.shared.send.iter().zip([left, right]) {
            for (slot, &sample) in sent.iter().zip(side) {
                slot.store(clean(sample * level).to_bits(), Ordering::Relaxed);
            }
        }
    }

    /// Replaces the sound with the return of input frame `from` on.
    fn receive(&mut self, clock: u64, from: u64, left: &mut [f32], right: &mut [f32]) {
        let level = load(&self.levels.back);
        let written = self.shared.written.load(Ordering::Acquire);
        // Behind what the ring still holds: the input ran on without the output.
        if written.saturating_sub(from) > (RING - RING / 4) as u64 {
            self.shared.take_down();
            return;
        }
        let ready = usize::try_from(written.saturating_sub(from)).unwrap_or(usize::MAX);
        let mut late = 0_u32;
        for (index, (l, r)) in left.iter_mut().zip(right.iter_mut()).enumerate() {
            let at = place(from.saturating_add(index as u64));
            let heard = index < ready && clock.saturating_add(index as u64) >= self.silent_until;
            late = late.saturating_add(u32::from(index >= ready));
            let [left_ring, right_ring] = &self.shared.ring;
            let side = |ring: &[AtomicU32]| {
                ring.get(at)
                    .filter(|_| heard)
                    .map_or(0.0, |slot| load(slot) * level)
            };
            *l = side(left_ring);
            *r = side(right_ring);
        }
        if late == 0 {
            self.starved = 0;
            return;
        }
        self.shared
            .missed
            .fetch_add(u64::from(late), Ordering::Relaxed);
        self.starved = self.starved.saturating_add(late);
        // A quarter of a second without a return is no hiccup.
        if self.starved > self.shared.rate / 4 {
            self.starved = 0;
            self.shared.take_down();
        }
    }
}

impl ExternalBlock for LoopBlock {
    /// At most [`BLOCK`] frames, as the engine renders them; the sound passes otherwise.
    fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        if self.offline
            || left.len() > BLOCK
            || self
                .shared
                .playing
                .fetch_max(self.number, Ordering::Relaxed)
                > self.number
        {
            return;
        }
        if self.mode == LoopMode::SendOnly {
            self.send(left, right);
            return;
        }
        let clock = self.shared.clock.load(Ordering::Relaxed);
        if let Some(from) = self.shared.read_at(clock) {
            self.send(left, right);
            self.receive(clock, from, left, right);
        }
    }

    /// What was sent before still comes back: it is not heard. The effect itself rings on.
    fn reset(&mut self) {
        self.silent_until = self
            .shared
            .clock
            .load(Ordering::Relaxed)
            .saturating_add(u64::from(self.latency()));
    }

    fn latency(&self) -> u32 {
        if self.mode == LoopMode::SendOnly || self.offline || self.shared.down() {
            0
        } else {
            self.shared.latency.load(Ordering::Relaxed)
        }
    }

    /// An export runs faster than the effect can: the sound passes without it.
    fn set_offline(&mut self, offline: bool) {
        self.offline = offline;
    }
}
