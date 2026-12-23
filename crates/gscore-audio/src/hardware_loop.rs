//! A hardware loop (M32): a sound leaves a chain for a physical effect on spare outputs of
//! the audio interface and comes back on its inputs. Design note:
//! `docs/milestones/m32-design-external-sends.md`.
//!
//! To the chain it is an external block, as a plugin is ([`LoopSource`]). Three ends share
//! one buffer in each direction, all made off the audio thread:
//!
//! - the **block** leaves what goes out and picks up what came back ([`LoopSource`]),
//! - the **output stream** writes it to the send's channels, right after the engine
//!   rendered it ([`LoopOutput`], see [`crate::SynthEngine::set_loop_outputs`]),
//! - the **input stream** hands over what arrives ([`LoopInput`]).
//!
//! The output stream's frames are the loop's clock. The block reads the return a fixed
//! distance behind it, so the delay stays the same while the streams run, also when a chain
//! rests in between. When the return stays away the loop is *down*: nothing is sent, the
//! sound passes unchanged, and it starts again when the input delivers.
//!
//! Nothing here allocates, locks or waits once made.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, AtomicU64, Ordering};

use gscore_guitar::{ExternalBlock, ExternalSource};

use crate::BLOCK;
use crate::loop_click::{CLICK, click, find};

/// Frames of the return kept (0.34 s at 192 kHz).
const RING: usize = 65_536;
/// The furthest the block reads behind the input, in frames: the rest of the ring is room
/// for what the input writes meanwhile.
pub const MAX_MARGIN: u32 = 16_384;
/// The longest delay a loop can have, in frames: what the mixer can make up for.
pub const MAX_LOOP_LATENCY: u32 = 16_384;
/// No distance between output and input is set: the loop is down.
const DOWN: i64 = i64::MIN;
/// The level of the clicks that measure a loop, linear (-20 dBFS).
const CLICK_LEVEL: f32 = 0.1;
/// Clicks per measurement: the delay must be the same for all.
const CLICKS: u64 = 3;
/// How far their delays may differ, in frames.
const STEADY: usize = 8;
/// No click has been placed yet.
const NOT_YET: u64 = u64::MAX;

/// The channels one direction uses, counted from 1 as interfaces label them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoopChannels {
    Mono(u16),
    Stereo(u16, u16),
}

impl LoopChannels {
    /// As one number, 0 for none, to be changed while it plays.
    fn pack(channels: Option<Self>) -> u32 {
        match channels {
            None => 0,
            Some(LoopChannels::Mono(only)) => u32::from(only),
            Some(LoopChannels::Stereo(left, right)) => u32::from(left) | (u32::from(right) << 16),
        }
    }

    fn unpack(packed: u32) -> Option<Self> {
        let [a, b, c, d] = packed.to_le_bytes();
        match (u16::from_le_bytes([a, b]), u16::from_le_bytes([c, d])) {
            (0, _) => None,
            (only, 0) => Some(LoopChannels::Mono(only)),
            (left, right) => Some(LoopChannels::Stereo(left, right)),
        }
    }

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
    /// The channels ([`LoopChannels::pack`]): they may change while it plays.
    send_to: AtomicU32,
    back_from: AtomicU32,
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
    /// The distance the loops of one pair of streams line up with, so that one measured
    /// delay holds for all of them.
    common: Arc<AtomicI64>,
    /// A measurement plays its clicks instead of what the chains send, the first one at
    /// output frame `click_at` ([`NOT_YET`]: when the streams are lined up).
    probing: AtomicBool,
    click_at: AtomicU64,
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
    /// The streams no longer fit: every loop on them lines up anew.
    fn take_down(&self) {
        self.common.store(DOWN, Ordering::Relaxed);
        self.rest();
    }

    /// The loop is down until the input has delivered a margin of new sound.
    fn rest(&self) {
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
        if self.back_from.load(Ordering::Relaxed) == 0 {
            return None;
        }
        let clock = i64::try_from(clock).ok()?;
        let distance = self.distance.load(Ordering::Relaxed);
        if distance != DOWN {
            return u64::try_from(clock.saturating_add(distance)).ok();
        }
        let written = self.written.load(Ordering::Acquire);
        if written < self.resume.load(Ordering::Relaxed) {
            return None;
        }
        let nearest = i64::try_from(written.checked_sub(u64::from(self.margin))?).ok()?;
        // As the other loops of these streams, unless the streams have drifted apart.
        let common = self.common.load(Ordering::Relaxed);
        let shared = clock.saturating_add(common);
        let from = if common != DOWN && shared.abs_diff(nearest) <= u64::from(self.margin) {
            shared
        } else {
            self.common
                .store(nearest.saturating_sub(clock), Ordering::Relaxed);
            nearest
        };
        self.distance
            .store(from.saturating_sub(clock), Ordering::Relaxed);
        self.aligned.fetch_add(1, Ordering::Relaxed);
        u64::try_from(from).ok()
    }

    fn down(&self) -> bool {
        self.back_from.load(Ordering::Relaxed) == 0 || self.distance.load(Ordering::Relaxed) == DOWN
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
        Self::on(rate, Some(route), margin, Arc::new(AtomicI64::new(DOWN)))
    }

    /// `count` loops without a route on one pair of streams: a delay measured on one holds
    /// for the others.
    pub fn group(rate: u32, margin: u32, count: usize) -> Vec<(Self, LoopOutput, LoopInput)> {
        let common = Arc::new(AtomicI64::new(DOWN));
        (0..count)
            .map(|_| Self::on(rate, None, margin, Arc::clone(&common)))
            .collect()
    }

    fn on(
        rate: u32,
        route: Option<LoopRoute>,
        margin: u32,
        common: Arc<AtomicI64>,
    ) -> (Self, LoopOutput, LoopInput) {
        static SERIAL: AtomicU32 = AtomicU32::new(0);
        let zeros = |frames: usize| (0..frames).map(|_| AtomicU32::new(0)).collect();
        let margin = margin.clamp(BLOCK as u32, MAX_MARGIN);
        let shared = Arc::new(Shared {
            rate,
            serial: SERIAL.fetch_add(1, Ordering::Relaxed),
            margin,
            send_to: AtomicU32::new(LoopChannels::pack(route.map(|route| route.send))),
            back_from: AtomicU32::new(LoopChannels::pack(route.and_then(|route| route.back))),
            send: std::array::from_fn(|_| std::array::from_fn(|_| AtomicU32::new(0))),
            clock: AtomicU64::new(0),
            ring: [zeros(RING), zeros(RING)],
            written: AtomicU64::new(0),
            distance: AtomicI64::new(DOWN),
            common,
            probing: AtomicBool::new(false),
            click_at: AtomicU64::new(NOT_YET),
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
                channels: None,
                block: [[0.0; BLOCK]; 2],
                click: click(),
            },
            LoopInput { shared },
        )
    }

    /// Other channels from now on (`None`: none, the sound passes). The route must have
    /// passed [`LoopRoute::check`].
    pub fn set_route(&self, route: Option<LoopRoute>) {
        let send = LoopChannels::pack(route.map(|route| route.send));
        let back = LoopChannels::pack(route.and_then(|route| route.back));
        let before = (
            self.shared.send_to.swap(send, Ordering::Relaxed),
            self.shared.back_from.swap(back, Ordering::Relaxed),
        );
        if before != (send, back) {
            self.shared.rest();
        }
    }

    /// The delay outside the app, from the output to the input, in frames: what
    /// [`LoopMeasurement`] finds. The block's own margin is added.
    pub fn set_interface_delay(&self, frames: u32) {
        self.set_latency(frames.saturating_add(self.shared.margin));
    }

    /// Starts to measure the delay with a few quiet clicks (about two seconds): what the
    /// chains send is silent meanwhile. `None` if one is running or nothing comes back.
    pub fn measure(&self) -> Option<LoopMeasurement> {
        let shared = &self.shared;
        if shared.back_from.load(Ordering::Relaxed) == 0
            || shared.probing.swap(true, Ordering::AcqRel)
        {
            return None;
        }
        shared.click_at.store(NOT_YET, Ordering::Release);
        Some(LoopMeasurement {
            since: shared.clock.load(Ordering::Relaxed),
            aligned: 0,
            next: None,
            heard: Default::default(),
            shared: Arc::clone(shared),
        })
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

    /// The input frame read at output frame 0; `None` while the loop is down.
    pub fn distance(&self) -> Option<i64> {
        Some(self.shared.distance.load(Ordering::Relaxed)).filter(|d| *d != DOWN)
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
    /// Where the block taken last goes.
    channels: Option<LoopChannels>,
    block: [[f32; BLOCK]; 2],
    click: Vec<f32>,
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
        self.channels = LoopChannels::unpack(self.shared.send_to.load(Ordering::Relaxed));
        for (block, send) in self.block.iter_mut().zip(&self.shared.send) {
            for (sample, sent) in block.iter_mut().zip(send) {
                *sample = f32::from_bits(sent.swap(0, Ordering::Relaxed));
            }
        }
        if self.shared.probing.load(Ordering::Acquire) {
            self.play_clicks();
        }
        self.shared
            .clock
            .fetch_add(frames as u64, Ordering::Relaxed);
    }

    /// A measurement's clicks, half a second apart, in place of the block taken.
    fn play_clicks(&mut self) {
        let clock = self.shared.clock.load(Ordering::Relaxed);
        let mut first = self.shared.click_at.load(Ordering::Relaxed);
        if first == NOT_YET && self.shared.read_at(clock).is_some() {
            // What the chains sent before has come back by then.
            first = clock.saturating_add(u64::from(self.shared.rate / 2));
            self.shared.click_at.store(first, Ordering::Release);
        }
        let gap = gap(self.shared.rate);
        let [left, right] = &mut self.block;
        for (frame, (l, r)) in (clock..).zip(left.iter_mut().zip(right.iter_mut())) {
            let sample = frame
                .checked_sub(first)
                .filter(|since| since / gap < CLICKS)
                .and_then(|since| usize::try_from(since % gap).ok())
                .and_then(|at| self.click.get(at))
                .map_or(0.0, |sample| sample * CLICK_LEVEL);
            *l = sample;
            *r = sample;
        }
    }

    /// What output `channel` (from 1) plays at frame `at` of the block taken: silence on
    /// every channel but the send's.
    pub fn sample(&self, at: usize, channel: usize) -> f32 {
        let [left, right] = &self.block;
        let side = |side: &[f32; BLOCK]| side.get(at).copied().unwrap_or(0.0);
        match self.channels {
            Some(LoopChannels::Mono(only)) if usize::from(only) == channel => {
                0.5 * (side(left) + side(right))
            }
            Some(LoopChannels::Stereo(first, _)) if usize::from(first) == channel => side(left),
            Some(LoopChannels::Stereo(_, second)) if usize::from(second) == channel => side(right),
            _ => 0.0,
        }
    }
}

/// The input stream's end.
pub struct LoopInput {
    shared: Arc<Shared>,
}

impl std::fmt::Debug for LoopInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LoopInput").finish_non_exhaustive()
    }
}

impl LoopInput {
    /// Hands over one callback's frames of `width` interleaved channels. Returns whether they
    /// were taken: not if a return channel is missing or the buffer is not whole frames.
    pub fn push<T: Copy>(&mut self, input: &[T], width: usize, convert: impl Fn(T) -> f32) -> bool {
        if width == 0 || !input.len().is_multiple_of(width) {
            return false;
        }
        let mut at = self.shared.written.load(Ordering::Relaxed);
        let Some(channels) = LoopChannels::unpack(self.shared.back_from.load(Ordering::Relaxed))
        else {
            // Nobody listens, but the loops on one stream count its frames alike.
            let frames = (input.len() / width) as u64;
            self.shared
                .written
                .store(at.saturating_add(frames), Ordering::Release);
            return true;
        };
        if channels.all().any(|c| c == 0 || usize::from(c) > width) {
            return false;
        }
        let (left, right) = match channels {
            LoopChannels::Mono(only) => (only, only),
            LoopChannels::Stereo(left, right) => (left, right),
        };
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

/// Frames from one click of a measurement to the next, and the longest delay it finds.
fn gap(rate: u32) -> u64 {
    u64::from(rate / 2).max(CLICK as u64)
}

/// What a measurement found.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MeasuredDelay {
    /// Frames from the output to the input, for [`HardwareLoop::set_interface_delay`].
    pub frames: u32,
    pub rate: u32,
    /// The level the click came back with, against how it went out.
    pub gain_db: f32,
}

/// A running measurement ([`HardwareLoop::measure`]); dropping it ends the clicks.
#[derive(Debug)]
pub struct LoopMeasurement {
    shared: Arc<Shared>,
    /// The output's clock when it began.
    since: u64,
    /// How often the streams were lined up when the first click was placed.
    aligned: u32,
    /// The input frame to copy next, once the clicks are placed.
    next: Option<u64>,
    /// The return from where the block would read the first click on.
    heard: [Vec<f32>; 2],
}

impl std::fmt::Debug for Shared {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Shared").finish_non_exhaustive()
    }
}

impl Drop for LoopMeasurement {
    fn drop(&mut self) {
        self.shared.probing.store(false, Ordering::Release);
    }
}

impl LoopMeasurement {
    /// Takes what has come back; the result when all clicks had their time. Call it every
    /// few milliseconds, off the audio thread. It ends by itself only while the output runs.
    pub fn poll(&mut self) -> Option<Result<MeasuredDelay, String>> {
        let shared = &self.shared;
        let rate = shared.rate;
        let written = shared.written.load(Ordering::Acquire);
        let next = match self.next {
            Some(next) => next,
            None => {
                let first = shared.click_at.load(Ordering::Acquire);
                if first == NOT_YET {
                    let waited = shared
                        .clock
                        .load(Ordering::Relaxed)
                        .saturating_sub(self.since);
                    return (waited > u64::from(rate).saturating_mul(3))
                        .then(|| Err("Nothing arrives from the interface's input.".to_owned()));
                }
                self.aligned = shared.aligned.load(Ordering::Relaxed);
                let distance = shared.distance.load(Ordering::Relaxed);
                let from = i64::try_from(first).ok()?.saturating_add(distance);
                // Down again already: the check below says so.
                let from = u64::try_from(from).unwrap_or(written);
                self.next = Some(from);
                from
            }
        };
        if shared.down() || shared.aligned.load(Ordering::Relaxed) != self.aligned {
            return Some(Err(
                "The interface dropped sound while measuring. Try again.".to_owned(),
            ));
        }
        if written.saturating_sub(next) > (RING / 2) as u64 {
            return Some(Err(
                "The computer was too busy to measure. Try again.".to_owned()
            ));
        }
        for at in next..written {
            for (heard, ring) in self.heard.iter_mut().zip(&shared.ring) {
                heard.push(ring.get(place(at)).map_or(0.0, load));
            }
        }
        self.next = Some(next.max(written));
        let gap = usize::try_from(gap(rate)).unwrap_or(usize::MAX);
        let whole = gap.saturating_mul(CLICKS as usize).saturating_add(CLICK);
        let [left, right] = &self.heard;
        if left.len() < whole {
            return None;
        }
        Some(
            result(left, gap, shared.margin, rate)
                .or_else(|_| result(right, gap, shared.margin, rate)),
        )
    }
}

/// The delay of the clicks in `heard`, which begins a margin before the first could arrive.
fn result(heard: &[f32], gap: usize, margin: u32, rate: u32) -> Result<MeasuredDelay, String> {
    let shape = click();
    let mut found = Vec::new();
    for part in heard.chunks_exact(gap).take(CLICKS as usize) {
        found.push(find(part, &shape).ok_or(
            "The click did not come back. Check the cables, the channels and the input's gain.",
        )?);
    }
    found.sort_by_key(|(at, _)| *at);
    let (Some(first), Some(&(at, gain)), Some(last)) =
        (found.first(), found.get(found.len() / 2), found.last())
    else {
        return Err("The measurement was too short. Try again.".to_owned());
    };
    if last.0.saturating_sub(first.0) > STEADY {
        return Err("The delay changed from click to click. Try again.".to_owned());
    }
    let whole = u32::try_from(at).unwrap_or(u32::MAX);
    if whole > MAX_LOOP_LATENCY {
        return Err(format!(
            "The sound comes back after {} ms, more than the app can make up for.",
            u64::from(whole.saturating_sub(margin)).saturating_mul(1000) / u64::from(rate.max(1))
        ));
    }
    Ok(MeasuredDelay {
        frames: whole.saturating_sub(margin),
        rate,
        gain_db: 20.0 * (gain / CLICK_LEVEL).max(1e-6).log10(),
    })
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
        if sample_rate != self.shared.rate || !self.shared.claim(self.user) {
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
