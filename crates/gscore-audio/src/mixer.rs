//! The mixer of the synth engine: every track of the sequence is a strip, as on a mixing
//! desk.
//!
//! ```text
//!  SoundFont channels ─┐                                ┌──────────────────────► master chain ─► master ─► out
//!  (or the strings)    ├─► chain ─► fader ─► pan ──────┼─► reverb send ─► reverb bus ─┤
//!                      │                                ├─► comp send ───► comp bus ───┤
//!                      │                                └─► chorus send ─► chorus bus ─┘
//! ```
//!
//! - **Buses** ([`Bus`]): the reverb bus (a reverb or a room, all wet; it hears the sends
//!   in mono and makes them stereo), the compressor bus (a chain, usually a compressor
//!   driven hard: parallel or "New York" compression, blended in under the dry tracks) and
//!   the chorus bus (the tracks' Chorus values, all wet; it hears the sends in mono and
//!   makes them stereo).
//!
//! - **Sources:** a SoundFont track gets the MIDI channels it plays on, each rendered apart
//!   by our fork of RustySynth (`vendor/rustysynth`): its own channel and those it borrows
//!   for bends. A track played by modelled strings gets its strings (mono).
//! - **Chain** first, at the source's full level, so a fader does not change how hard an
//!   amp is driven; then the **fader and pan**, then the post-fader **reverb send**.
//! - The song's **volume, pan and reverb send** (MIDI CC 7, 10 and 91, from its setup, its
//!   automation and the mixer's live changes) move the strip: the synthesizer itself stays
//!   at full volume and centred, so the levels are the same as when it applied them (the
//!   same square law, and our centre pan gives back the synthesizer's).
//! - **Tracks sharing a MIDI channel** (Guitar Pro allows it) are one signal: the first
//!   track with that channel owns it, the others are linked to it (the interface shows
//!   them together); their notes still come and go with their own mute and solo.
//! - **A drum track** stays one strip: its channel's sound is split into the kit's parts
//!   by the fork (kick, snare, hi-hat, toms, cymbals, the rest), each part through its own
//!   chain, then the parts summed and through the track's own chain (the drum bus). One with
//!   several sounds has a mix (parts, room, chain) for each, by the engine key of the
//!   sound's lane; what it plays goes through the one in force, and the others ring out.
//! - **Meters** measure each strip after its fader, the reverb bus and the master
//!   ([`crate::Meters`]).
//!
//! Nothing here allocates or waits: it runs in the audio callback.

use std::sync::Arc;

use gscore_guitar::Chain;
use gscore_play::{MidiEvent, NEUTRAL_LEVEL, Sequence, controller};
use rustysynth::PARTS;

use crate::chains::{ChainKnobs, MAX_TONES, TrackTones};
use crate::compensation::Delay;
mod fades;
mod sends;
use crate::meters::{Ballistics, Meters, Needle, Peak, Which, peak_of};
use crate::spectrum::SpectrumAnalyzer;
use crate::synth::BLOCK;
use fades::{Hush, Leaving};
use sends::Sends;
pub(crate) use sends::StripSound;

/// MIDI channels of the synthesizer.
pub(crate) const CHANNELS: usize = 16;
/// The most a song's loudness gain may turn it down or up, dB: a nearly silent song is
/// not blown up into noise, a very loud one not pushed into the floor.
pub const LOUDNESS_RANGE_DB: (f32, f32) = (-12.0, 12.0);
/// How long a new loudness gain takes to settle (the time constant, seconds): slow
/// enough to be no jump, quick enough to be done within a bar.
const LOUDNESS_GLIDE_SECONDS: f32 = 0.4;
/// The tracks of a sequence that get a strip (a song has at most a few dozen).
pub(crate) const MAX_STRIPS: usize = 64;

/// The gain of a General MIDI channel volume (0-127): a square law, as synthesizers do.
pub(crate) fn volume_gain(volume: u8) -> f32 {
    let share = f32::from(volume.min(127)) / 127.0;
    share * share
}

/// How much louder the reverb bus returns than its reverb plays, in dB. The reverb block is
/// voiced 4-6 dB under the dry signal when all wet (right for an insert), so on the bus a
/// full send came back well under the track; with this a 100 % send returns at about the
/// dry track's loudness (a reverb's peaks still read lower: it spreads a hit over its tail).
pub(crate) const REVERB_RETURN_DB: f32 = 6.0;

/// The share of the way to a new dynamics level taken each block (about 6 ms to get most of
/// the way): at once for the ear, without a click on a note that rings on.
const LEVEL_GLIDE: f32 = 0.2;

/// The next block's gain on the way from `gain` to that of the dynamics `level`.
fn glide_level(gain: f32, level: u8) -> f32 {
    let target = 10.0_f32.powf(gscore_play::level_db(level) / 20.0);
    let next = gain + (target - gain) * LEVEL_GLIDE;
    if (next - target).abs() < 1e-4 {
        target
    } else {
        next
    }
}

/// Left and right gains for a pan (0 left, 64 middle, 127 right), equal power, 1 in the
/// middle.
pub(crate) fn pan_gains(pan: u8) -> (f32, f32) {
    let angle = f32::from(pan.min(127)) / 127.0 * std::f32::consts::FRAC_PI_2;
    let boost = std::f32::consts::SQRT_2;
    (angle.cos() * boost, angle.sin() * boost)
}

/// Gives a drum part's stereo sound its `level` (127 unity) and `pan` (64 leaves it as it is).
fn place_part(left: &mut [f32], right: &mut [f32], level: u8, pan: u8) {
    if level >= 127 && pan == 64 {
        return;
    }
    let (ll, lr, rr, rl) = part_pan(pan);
    let gain = f32::from(level) / 127.0;
    for (l, r) in left.iter_mut().zip(right.iter_mut()) {
        let (from_l, from_r) = (*l, *r);
        *l = (from_l * ll + from_r * lr) * gain;
        *r = (from_r * rr + from_l * rl) * gain;
    }
}

/// How a drum part's stereo image moves for `pan` (0 left, 64 centre, 127 right): the
/// weights `(left from left, left from right, right from right, right from left)`. Towards
/// a side the far channel fades out and folds into the near one (scaled by about 0.7, so a
/// hit in the middle stays about as loud), so the whole hit moves instead of half of a
/// stereo sample being lost as a balance would.
fn part_pan(pan: u8) -> (f32, f32, f32, f32) {
    const FOLD: f32 = std::f32::consts::FRAC_1_SQRT_2;
    let p = ((f32::from(pan.min(127)) - 64.0) / 63.0).clamp(-1.0, 1.0);
    if p < 0.0 {
        (1.0, -p * FOLD, 1.0 + p, 0.0)
    } else {
        (1.0 - p, 0.0, 1.0, p * FOLD)
    }
}

/// One track's strip.
#[derive(Debug, Clone, Copy)]
struct Strip {
    /// The song's track it plays (its chain and meter are that track's).
    song_track: usize,
    /// The MIDI channel its sound comes on (a drum track's parts come from it).
    channel: usize,
    /// Whether it is a drum track, its sound split into the kit's parts.
    drums: bool,
    /// Which kit mix it plays: the engine key of its sound's lane (its first: the track).
    mix: usize,
    volume: u8,
    pan: u8,
    reverb: u8,
    chorus: u8,
    /// The level its dynamics give it behind its chain, and the gain now (it glides there).
    level: u8,
    level_gain: f32,
    /// The wah sign in force in its score, for a wah block in its chain.
    wah: Option<bool>,
    peak: Peak,
    /// The peak before the chain (after the trim), for the input meter.
    input_peak: Peak,
    /// The peak after the chain (and its output level), for the chain's output meter.
    output_peak: Peak,
}

impl Default for Strip {
    fn default() -> Self {
        Strip {
            song_track: usize::MAX,
            channel: 0,
            drums: false,
            mix: usize::MAX,
            volume: 100,
            pan: 64,
            reverb: 0,
            chorus: 0,
            level: NEUTRAL_LEVEL,
            level_gain: 1.0,
            wah: None,
            peak: Peak::default(),
            input_peak: Peak::default(),
            output_peak: Peak::default(),
        }
    }
}

/// The mixer's buses: every track sends into them after its fader.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Bus {
    /// The reverb bus: the tracks' Reverb knob (MIDI CC 91) sends into it.
    Reverb,
    /// The compressor bus: each track's Comp send feeds it.
    Compressor,
    /// The chorus bus: the tracks' Chorus knob (MIDI CC 93) sends into it.
    Chorus,
}

impl Bus {
    /// Return gain including the wet reverb's make-up level.
    pub(crate) fn return_gain(self, level: u8, muted: bool) -> f32 {
        if muted {
            0.0
        } else if self == Self::Reverb {
            volume_gain(level) * 10.0_f32.powf(REVERB_RETURN_DB / 20.0)
        } else {
            volume_gain(level)
        }
    }

    /// Every bus, in the order the mixer runs them.
    pub(crate) const ALL: [Bus; 3] = [Bus::Reverb, Bus::Compressor, Bus::Chorus];

    fn index(self) -> usize {
        match self {
            Bus::Reverb => 0,
            Bus::Compressor => 1,
            Bus::Chorus => 2,
        }
    }
}

/// One bus: its chain, level (0-127) and mute, what was sent into it this block and what
/// comes out, and its meters.
struct BusState {
    chain: Option<Box<Chain>>,
    mix: (u8, bool),
    input: [[f32; BLOCK]; 2],
    output: [[f32; BLOCK]; 2],
    peak: Peak,
    needle: Needle,
    /// Its tail going away after a solo.
    hush: Hush,
}

impl BusState {
    fn new() -> Self {
        BusState {
            chain: None,
            mix: (127, false),
            input: [[0.0; BLOCK]; 2],
            output: [[0.0; BLOCK]; 2],
            peak: Peak::default(),
            needle: Needle::default(),
            hush: Hush::No,
        }
    }
}

/// What the strings give the mixer: each slot's mono output, the lane it belongs to, and
/// the plugin instruments' stereo outputs.
pub(crate) trait Strings {
    /// Whether the track at `position` has more than one lane (a sound change): its lanes
    /// are mixed separately, each through its own chain.
    fn separate_lanes(&self, position: usize) -> bool {
        let _ = position;
        false
    }
    /// The modelled slots of the sequence's track `position`: `(slot, lane key)`.
    fn slots_of(&self, position: usize) -> &[(usize, usize)] {
        let _ = position;
        &[]
    }
    /// The strings' output of `slot` this block.
    fn output(&self, slot: usize) -> &[f32] {
        let _ = slot;
        &[]
    }
    /// The plugin lanes of the sequence's track `position`.
    fn instrument_lanes(&self, position: usize) -> &[usize] {
        let _ = position;
        &[]
    }
    /// The stereo sound of the instrument on the lane key `lane`.
    fn instrument_output(&self, lane: usize) -> Option<(&[f32], &[f32])> {
        let _ = lane;
        None
    }
    /// How many frames late the instrument on the lane key `lane` is.
    fn lane_latency(&self, lane: usize) -> u32 {
        let _ = lane;
        0
    }
}

/// What the fork gives the mixer: each drum channel's parts of the block just rendered.
pub(crate) trait DrumParts {
    /// One part of `channel`'s last block (`side` 0 left, 1 right).
    fn part(&self, channel: usize, part: usize, side: usize) -> &[f32];
}

impl DrumParts for rustysynth::Synthesizer {
    fn part(&self, channel: usize, part: usize, side: usize) -> &[f32] {
        self.part_block(channel, part, side)
    }
}

/// The mixer of one engine.
pub(crate) struct Mixer {
    /// The synthesizer's output, channel by channel, left and right.
    channels: [[[f32; BLOCK]; 2]; CHANNELS],
    /// Which strip each channel's sound belongs to.
    channel_strip: [Option<usize>; CHANNELS],
    /// Whether a channel is some strip's own (the others are borrowed for bends).
    home: [bool; CHANNELS],
    /// The channels whose track just left the sequence: what rings there fades out.
    leaving: [Leaving; CHANNELS],
    /// How long a fade of a leaving track or a bus's tail takes, in frames.
    fade_frames: usize,
    strips: [Strip; MAX_STRIPS],
    count: usize,
    /// The sequence the strips were set up for (by address; the transport owns it).
    sequence: usize,
    /// Each track's chain.
    tones: TrackTones,
    /// Each drum track's part chains ([`PARTS`] of them), by the song's track index (as
    /// the chains: a strip's place in the sequence changes with mute, solo and excerpts).
    part_chains: [[Option<Box<Chain>>; PARTS]; MAX_TONES],
    /// Each drum track's part levels (0-127, 127 unity), by the song's track index.
    part_levels: [[u8; PARTS]; MAX_TONES],
    /// Each drum track's part pans (0 left, 64 centre, 127 right), by the song's track
    /// index: a balance, as the parts are stereo.
    part_pans: [[u8; PARTS]; MAX_TONES],
    /// Each drum track's part mutes and solos, by the song's track index.
    part_mutes: [[bool; PARTS]; MAX_TONES],
    part_solos: [[bool; PARTS]; MAX_TONES],
    /// Each drum track's part meters, by the song's track index and part.
    part_peaks: [[Peak; PARTS]; MAX_TONES],
    /// The buses ([`Bus::index`]).
    buses: [BusState; 3],
    /// The buses another engine runs for this one's strips (a render split over cores):
    /// the strips send into them all the same.
    buses_elsewhere: [bool; 3],
    /// Each track's send into the compressor bus (0-127), by the song's track index.
    comp_sends: [u8; MAX_TONES],
    /// Each track's input trim before its chain, in dB, by the song's track index.
    trim_db: [f32; MAX_TONES],
    /// Each drum track's room (one short shared room for its parts), by the song's track
    /// index.
    rooms: [Option<Box<Chain>>; MAX_TONES],
    /// The strip each kit mix belongs to, of the drum tracks with several sounds.
    kit_mixes: [Option<usize>; MAX_TONES],
    /// What the parts sent into each drum track's room this block, by the song's index.
    room_input: [[[f32; BLOCK]; 2]; MAX_TONES],
    /// Each drum part's send into its kit's room (0-127), by the song's track index.
    part_rooms: [[u8; PARTS]; MAX_TONES],
    /// Each drum kit's own send into its room (0-127), by the song's track index.
    room_sends: [u8; MAX_TONES],
    /// Each track's gain-reduction needle, by the song's track index.
    needles: [Needle; MAX_TONES],
    /// Whether the strips' own signal goes to the output. A stem render (a track stem or a
    /// bus stem) turns it off, so only what the caller wants is written.
    dry: bool,
    /// The master's chain, after the tracks and buses and before its fader.
    master_chain: Option<Box<Chain>>,
    master_peak: Peak,
    /// The song's loudness gain before the master's chain (linear): the one asked for,
    /// the one applied now (gliding toward it), and how far it glides each frame.
    loudness_target: f32,
    loudness: f32,
    loudness_glide: f32,
    /// A strip's signal on its way through, and a drum strip's parts summed.
    work: [[f32; BLOCK]; 2],
    parts_work: [[f32; BLOCK]; 2],
    meters: Arc<Meters>,
    /// The live spectrum of the one track the interface asked to see.
    spectrum: SpectrumAnalyzer,
    ballistics: Ballistics,
    /// Each strip's delay after its chain, making up for other tracks' plugin latency.
    compensation: Vec<Delay>,
    /// A delay line for each lane with an engine of its own, so lanes of different plugin
    /// latency meet on their track's strip.
    lane_delays: [Delay; gscore_play::MAX_LANES],
    /// Delay each sound's tap independently of its fully processed signal.
    send_delays: Vec<Delay>,
    /// The largest plugin latency of the tracks playing: every strip comes out this late.
    latency: usize,
    /// The drum kits whose parts wait for their latest part (a plugin in a part's chain):
    /// a delay per part for each of [`KIT_SLOTS`] kits, and the song track holding each.
    kit_delays: Vec<[Delay; PARTS]>,
    kit_owner: [Option<usize>; KIT_SLOTS],
    /// The dry mix and each bus's return, held back to the latest bus's plugin, and that
    /// bus's latency (the whole mix comes out this much later again).
    dry_delay: Delay,
    bus_delays: [Delay; 3],
    bus_latency: usize,
}

/// How many drum kits can have their parts' plugin latency made up (each takes a delay
/// per part, made with the mixer); further kits play their parts unaligned.
const KIT_SLOTS: usize = 4;

impl std::fmt::Debug for Mixer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Mixer")
            .field("strips", &self.count)
            .field("tones", &self.tones)
            .finish_non_exhaustive()
    }
}

impl Mixer {
    /// Tells every chain (tracks, drum parts, buses, master) the tempo played now, quarter
    /// notes a minute with the playback speed: a synced delay follows it. No allocation.
    pub(crate) fn set_transport(&mut self, transport: gscore_guitar::Transport) {
        self.tones.set_transport(transport);
        for chain in self.part_chains.iter_mut().flatten().flatten() {
            chain.set_transport(transport);
        }
        for bus in &mut self.buses {
            if let Some(chain) = &mut bus.chain {
                chain.set_transport(transport);
            }
        }
        if let Some(chain) = &mut self.master_chain {
            chain.set_transport(transport);
        }
    }

    /// A mixer for an engine at `sample_rate`. Allocates.
    pub(crate) fn new(sample_rate: u32) -> Self {
        Mixer {
            channels: [[[0.0; BLOCK]; 2]; CHANNELS],
            channel_strip: [None; CHANNELS],
            home: [false; CHANNELS],
            leaving: [Leaving::No; CHANNELS],
            fade_frames: fades::frames(sample_rate),
            strips: [Strip::default(); MAX_STRIPS],
            count: 0,
            sequence: 0,
            tones: TrackTones::new(),
            part_chains: std::array::from_fn(|_| std::array::from_fn(|_| None)),
            part_levels: [[127; PARTS]; MAX_TONES],
            part_pans: [[64; PARTS]; MAX_TONES],
            part_mutes: [[false; PARTS]; MAX_TONES],
            part_solos: [[false; PARTS]; MAX_TONES],
            part_peaks: [[Peak::default(); PARTS]; MAX_TONES],
            buses: [BusState::new(), BusState::new(), BusState::new()],
            buses_elsewhere: [false; 3],
            comp_sends: [0; MAX_TONES],
            trim_db: [0.0; MAX_TONES],
            rooms: std::array::from_fn(|_| None),
            kit_mixes: [None; MAX_TONES],
            room_input: [[[0.0; BLOCK]; 2]; MAX_TONES],
            part_rooms: [[0; PARTS]; MAX_TONES],
            room_sends: [0; MAX_TONES],
            needles: [Needle::default(); MAX_TONES],
            dry: true,
            master_chain: None,
            master_peak: Peak::default(),
            loudness_target: 1.0,
            loudness: 1.0,
            loudness_glide: 1.0
                - (-1.0 / (LOUDNESS_GLIDE_SECONDS * sample_rate.max(1) as f32)).exp(),
            work: [[0.0; BLOCK]; 2],
            parts_work: [[0.0; BLOCK]; 2],
            meters: Arc::new(Meters::default()),
            spectrum: SpectrumAnalyzer::new(sample_rate),
            ballistics: Ballistics::new(sample_rate, BLOCK),
            compensation: (0..MAX_STRIPS).map(|_| Delay::default()).collect(),
            lane_delays: std::array::from_fn(|_| Delay::default()),
            send_delays: (0..MAX_TONES).map(|_| Delay::default()).collect(),
            latency: 0,
            kit_delays: (0..KIT_SLOTS)
                .map(|_| std::array::from_fn(|_| Delay::default()))
                .collect(),
            kit_owner: [None; KIT_SLOTS],
            dry_delay: Delay::default(),
            bus_delays: std::array::from_fn(|_| Delay::default()),
            bus_latency: 0,
        }
    }

    /// The latest plugin latency among the parts of the song's drum track `track`.
    fn part_latency(&self, track: usize) -> u32 {
        self.part_chains.get(track).map_or(0, |parts| {
            parts
                .iter()
                .flatten()
                .map(|chain| chain.latency())
                .max()
                .unwrap_or(0)
        })
    }

    /// How late the song's track at `position` comes out of its chains: its lanes'
    /// sources and chains, its parts' (a kit) and its chain's.
    fn track_latency(&self, position: usize, strings: &impl Strings) -> u32 {
        let track = self.strips.get(position).map_or(0, |strip| strip.mix);
        let mut lane_latency = 0_u32;
        for &(_, lane) in strings.slots_of(position) {
            lane_latency = lane_latency.max(
                self.tones
                    .latency(lane)
                    .saturating_add(strings.lane_latency(lane)),
            );
        }
        for &lane in strings.instrument_lanes(position) {
            lane_latency = lane_latency.max(
                self.tones
                    .latency(lane)
                    .saturating_add(strings.lane_latency(lane)),
            );
        }
        if lane_latency > 0
            || !strings.slots_of(position).is_empty()
            || !strings.instrument_lanes(position).is_empty()
        {
            return lane_latency;
        }
        self.tones
            .latency(track)
            .saturating_add(self.part_latency(track))
    }

    /// The delay slot of the drum kit `track` whose parts must wait `latency` frames for
    /// the latest (taken if free; given back when none must wait).
    fn kit_slot(&mut self, track: usize, latency: usize) -> Option<usize> {
        let held = self
            .kit_owner
            .iter()
            .position(|owner| *owner == Some(track));
        if latency == 0 {
            if let Some(slot) = held.and_then(|slot| self.kit_owner.get_mut(slot)) {
                *slot = None;
            }
            return None;
        }
        held.or_else(|| {
            let free = self.kit_owner.iter().position(Option::is_none)?;
            if let Some(owner) = self.kit_owner.get_mut(free) {
                *owner = Some(track);
            }
            Some(free)
        })
    }

    /// The song's loudness gain in dB (clamped to [`LOUDNESS_RANGE_DB`]; NaN is 0), on
    /// the sum of the tracks and buses before the master's chain. With `glide` it moves
    /// there over about [`LOUDNESS_GLIDE_SECONDS`] (a new measurement while playing is
    /// no jump), otherwise at once (a file's first frame).
    pub(crate) fn set_loudness_gain(&mut self, db: f32, glide: bool) {
        let db = if db.is_finite() { db } else { 0.0 };
        let (low, high) = LOUDNESS_RANGE_DB;
        self.loudness_target = 10.0_f32.powf(db.clamp(low, high) / 20.0);
        if !glide {
            self.loudness = self.loudness_target;
        }
    }

    /// Applies the loudness gain to one block of the mix.
    fn apply_loudness(&mut self, left: &mut [f32], right: &mut [f32]) {
        let target = self.loudness_target;
        if self.loudness == target {
            if target != 1.0 {
                for sample in left.iter_mut().chain(right.iter_mut()) {
                    *sample *= target;
                }
            }
            return;
        }
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            self.loudness += (target - self.loudness) * self.loudness_glide;
            *l *= self.loudness;
            *r *= self.loudness;
        }
        // Close enough is there: the plain multiply above takes over.
        if (self.loudness - target).abs() < 1e-4 {
            self.loudness = target;
        }
    }

    /// The frames the whole mix comes out late (the largest plugin latency of the tracks
    /// playing, and of the buses after them).
    pub(crate) fn latency(&self) -> usize {
        self.latency.saturating_add(self.bus_latency)
    }

    /// The meters, to be read elsewhere.
    pub(crate) fn meters(&self) -> Arc<Meters> {
        Arc::clone(&self.meters)
    }

    /// The kit mix that what is struck on `channel` goes through, if it is a track's own.
    pub(crate) fn kit_mix(&self, channel: usize) -> Option<usize> {
        let strip = self.channel_strip.get(channel).copied().flatten()?;
        Some(self.strips.get(strip)?.mix)
    }

    /// The synthesizer's output buffers, channel by channel, to render into.
    pub(crate) fn channel_buffers(&mut self) -> &mut [[[f32; BLOCK]; 2]; CHANNELS] {
        &mut self.channels
    }

    /// Sets the strips up for `sequence` if they are not yet: one per track, each owning its
    /// channel (the first track of a channel owns it; a later one is linked). A strip that
    /// keeps its track keeps its fader, pan and send (a sequence rebuilt while playing).
    pub(crate) fn follow(&mut self, sequence: &Arc<Sequence>) {
        let address = Arc::as_ptr(sequence) as usize;
        if address == self.sequence {
            return;
        }
        self.sequence = address;
        let old = self.strips;
        let old_count = self.count;
        let old_channels = std::mem::replace(&mut self.channel_strip, [None; CHANNELS]);
        self.home = [false; CHANNELS];
        self.count = sequence.tracks.len().min(MAX_STRIPS);
        for (position, (strip, track)) in self
            .strips
            .iter_mut()
            .zip(&sequence.tracks)
            .take(self.count)
            .enumerate()
        {
            let song_track = track.track.get();
            let channel = usize::from(track.channel.get());
            let kept = old
                .iter()
                .take(old_count)
                .find(|old| old.song_track == song_track);
            *strip = match kept {
                // The levels and meters stay with the track, but its channel may have
                // moved: muting or soloing another track renumbers the channels of the
                // ones after it, and a drum strip finds its kit's parts by channel.
                Some(kept) => Strip {
                    channel,
                    drums: track.sound.percussion,
                    mix: song_track,
                    // The setup sent after this brings it back, if the track still has one.
                    level: NEUTRAL_LEVEL,
                    wah: None,
                    ..*kept
                },
                None => Strip {
                    song_track,
                    channel,
                    drums: track.sound.percussion,
                    mix: song_track,
                    volume: track.sound.volume,
                    pan: track.sound.pan,
                    reverb: track.sound.reverb,
                    chorus: track.sound.chorus,
                    level: NEUTRAL_LEVEL,
                    level_gain: 1.0,
                    wah: None,
                    peak: Peak::default(),
                    input_peak: Peak::default(),
                    output_peak: Peak::default(),
                },
            };
            if let Some(owner) = self.channel_strip.get_mut(channel)
                && owner.is_none()
            {
                *owner = Some(position);
            }
            if let Some(home) = self.home.get_mut(channel) {
                *home = true;
            }
        }
        self.kit_mixes = [None; MAX_TONES];
        let performed = sequence.performance.tracks.iter().take(self.count);
        for (position, track) in performed.enumerate() {
            if !track.sound.percussion || track.lanes.len() < 2 {
                continue;
            }
            for lane in &track.lanes {
                if let Some(owner) = self.kit_mixes.get_mut(lane.id) {
                    *owner = Some(position);
                }
            }
        }
        let old = old.get(..old_count).unwrap_or_default();
        self.keep_borrowed(&old_channels, old);
        self.move_delays(old);
        // Soloed, nothing of the tracks that left may ring on in the buses.
        let left = old.iter().any(|old| !self.has_strip(old.song_track));
        if sequence.performance.soloed && left {
            for bus in &mut self.buses {
                bus.hush.start(self.fade_frames);
            }
        }
        // Tracks that no longer play: their meters fall silent.
        for strip in old {
            if !self.has_strip(strip.song_track) && strip.song_track < MAX_TONES {
                self.meters
                    .publish(Which::Track(strip.song_track), Peak::default());
                self.settle_parts(strip.song_track, Peak::default());
            }
        }
        // A track that is no longer a drum kit has no parts to show.
        for position in 0..self.count {
            let Some(strip) = self.strips.get(position).copied() else {
                continue;
            };
            if !strip.drums && strip.song_track < MAX_TONES {
                self.settle_parts(strip.song_track, Peak::default());
            }
        }
    }

    /// Whether the song's track `song_track` has a strip.
    fn has_strip(&self, song_track: usize) -> bool {
        let mut strips = self.strips.iter().take(self.count);
        strips.any(|strip| strip.song_track == song_track)
    }

    /// After the strips were set up anew (`old`: those before, `old_channels`: whose each
    /// channel was): a bend's borrowed channel stays with its track while that plays on;
    /// a channel nobody has any more fades out.
    fn keep_borrowed(&mut self, old_channels: &[Option<usize>; CHANNELS], old: &[Strip]) {
        let strips = self.strips.get(..self.count).unwrap_or_default();
        for (((owner, home), leaving), before) in self
            .channel_strip
            .iter_mut()
            .zip(&self.home)
            .zip(&mut self.leaving)
            .zip(old_channels)
        {
            if *home {
                *leaving = Leaving::No;
                continue;
            }
            let Some(before) = before.and_then(|position| old.get(position)) else {
                continue;
            };
            *owner = strips
                .iter()
                .position(|strip| strip.song_track == before.song_track);
            if owner.is_none() {
                // At its fader's level, as it was heard.
                let gain = volume_gain(before.volume) * before.level_gain;
                let (left, right) = pan_gains(before.pan);
                *leaving = Leaving::Fading {
                    at: 0,
                    gain: [gain * left, gain * right],
                };
            }
        }
    }

    /// Gives every strip the delay line its track had before (`old`: the strips before),
    /// so none hands out what another track left in it; the other lines are emptied.
    fn move_delays(&mut self, old: &[Strip]) {
        let mut holds = [None; MAX_STRIPS];
        for (holds, strip) in holds.iter_mut().zip(old) {
            *holds = Some(strip.song_track);
        }
        for (position, strip) in self.strips.iter().take(self.count).enumerate() {
            let track = Some(strip.song_track);
            if let Some(from) = holds.iter().position(|holds| *holds == track)
                && from != position
                && from.max(position) < self.compensation.len()
            {
                holds.swap(from, position);
                self.compensation.swap(from, position);
            }
        }
        let now = self.strips.iter().take(self.count);
        let now = now.map(|strip| Some(strip.song_track));
        let now = now.chain(std::iter::repeat(None));
        for ((delay, holds), now) in self.compensation.iter_mut().zip(holds).zip(now) {
            if now.is_none() || holds != now {
                delay.clear();
            }
        }
    }

    /// Whether `channel`'s left-over sound has just faded out: its voices can end now.
    pub(crate) fn take_faded(&mut self, channel: usize) -> bool {
        self.leaving
            .get_mut(channel)
            .is_some_and(|leaving| leaving.take_done(self.fade_frames))
    }

    /// Silences the meters of every part of `track` (a drum track that no longer plays or
    /// is no longer a kit).
    fn settle_parts(&mut self, track: usize, peak: Peak) {
        if let Some(peaks) = self.part_peaks.get_mut(track) {
            *peaks = [peak; PARTS];
        }
        for part in 0..PARTS {
            self.meters.publish(Which::Part(track, part), peak);
        }
    }

    /// Takes an event for the synthesizer: the strips' controllers (volume, pan, reverb
    /// send) stay here and `false` comes back; anything else is the synthesizer's (`true`).
    /// `track` is the sequence's track the event belongs to, if known: a note on a channel
    /// that is no strip's own lends that channel to it (a bend).
    pub(crate) fn take(&mut self, event: &MidiEvent, track: Option<usize>) -> bool {
        match *event {
            MidiEvent::NoteOn { channel, .. } => {
                let channel = usize::from(channel.get());
                if let Some(track) = track.filter(|&track| track < self.count)
                    && !self.home.get(channel).copied().unwrap_or(true)
                    && let Some(owner) = self.channel_strip.get_mut(channel)
                {
                    *owner = Some(track);
                    if let Some(leaving) = self.leaving.get_mut(channel) {
                        *leaving = Leaving::No;
                    }
                }
                true
            }
            MidiEvent::Control {
                channel,
                controller:
                    controller @ (controller::DYNAMICS | controller::WAH | controller::DRUM_SOUND),
                value,
            } => {
                let owner = self.channel_strip.get(usize::from(channel.get())).copied();
                let position = track.or(owner.flatten());
                let position = position.filter(|&position| position < self.count);
                if let Some(strip) = position.and_then(|position| self.strips.get_mut(position)) {
                    if controller == controller::DRUM_SOUND {
                        // Too many sounds for one each: the track's own mix.
                        let owner = self.kit_mixes.get(usize::from(value)).copied();
                        let has = owner.flatten().is_some() && owner.flatten() == position;
                        strip.mix = if has { value.into() } else { strip.song_track };
                    } else if controller == controller::WAH {
                        strip.wah = gscore_play::wah_sign(value);
                    } else {
                        strip.level = value.min(127);
                    }
                }
                false
            }
            MidiEvent::Control {
                channel,
                controller,
                value,
            } => {
                let target = match controller {
                    controller::VOLUME => 0,
                    controller::PAN => 1,
                    controller::REVERB => 2,
                    controller::CHORUS => 3,
                    _ => return true,
                };
                // A borrowed channel's setup carries its next borrower's values, sent before
                // that borrower's note takes the channel over: they would land on the strip
                // that borrowed it last (a drum kit or guitar panned hard to the other side
                // for a while). A strip takes its values from its own channel only.
                if !self
                    .home
                    .get(usize::from(channel.get()))
                    .copied()
                    .unwrap_or(false)
                {
                    return false;
                }
                let strip = self
                    .channel_strip
                    .get(usize::from(channel.get()))
                    .copied()
                    .flatten()
                    .and_then(|position| self.strips.get_mut(position));
                if let Some(strip) = strip {
                    let value = value.min(127);
                    match target {
                        0 => strip.volume = value,
                        1 => strip.pan = value,
                        2 => strip.reverb = value,
                        _ => strip.chorus = value,
                    }
                }
                false
            }
            _ => true,
        }
    }

    /// Gives `track` the chain `chain` (`None`: none) with `settings`. Returns the chain it
    /// replaces, to be freed off the audio thread.
    pub(crate) fn set_chain(
        &mut self,
        track: usize,
        chain: Option<Box<Chain>>,
        knobs: ChainKnobs,
    ) -> Option<Box<Chain>> {
        if let Some(line) = self.send_delays.get_mut(track) {
            line.clear();
        }
        self.tones.set_chain(track, chain, knobs)
    }

    /// New knob values for the chain of `track`, heard at once.
    pub(crate) fn set_chain_settings(&mut self, track: usize, knobs: ChainKnobs) {
        self.tones.set_settings(track, knobs);
        if let Some(line) = self.send_delays.get_mut(track)
            && self.tones.chain(track).and_then(Chain::send_tap).is_none()
        {
            line.clear();
        }
    }

    /// Whether the chain of `track` plays the measured acoustic body.
    pub(crate) fn hears_air(&mut self, track: usize) -> bool {
        self.tones
            .chain(track)
            .is_some_and(|chain| chain.hears_air())
    }

    /// Gives `part` of the song's drum track `track` the chain `chain` (`None`: none) with
    /// its knob values. Returns the chain it replaces, to be freed off the audio thread.
    pub(crate) fn set_part_chain(
        &mut self,
        track: usize,
        part: usize,
        chain: Option<Box<Chain>>,
        knobs: ChainKnobs,
    ) -> Option<Box<Chain>> {
        let mut chain = chain;
        if let Some(chain) = &mut chain {
            chain.set_settings(&knobs.settings);
            chain.set_output_db(knobs.output_db);
        }
        let slot = self
            .part_chains
            .get_mut(track)
            .and_then(|parts| parts.get_mut(part))?;
        std::mem::replace(slot, chain)
    }

    /// New knob values for `part` of the song's drum track `track`, heard at once.
    pub(crate) fn set_part_chain_settings(&mut self, track: usize, part: usize, knobs: ChainKnobs) {
        if let Some(chain) = self
            .part_chains
            .get_mut(track)
            .and_then(|parts| parts.get_mut(part))
            .and_then(Option::as_mut)
        {
            chain.set_settings(&knobs.settings);
            chain.set_output_db(knobs.output_db);
        }
    }

    /// The mixing level of `part` of the song's drum track `track` (0-127, 127 unity),
    /// heard at once.
    pub(crate) fn set_part_level(&mut self, track: usize, part: usize, level: u8) {
        if let Some(slot) = self
            .part_levels
            .get_mut(track)
            .and_then(|levels| levels.get_mut(part))
        {
            *slot = level.min(127);
        }
    }

    /// The pan of `part` of the song's drum track `track` (0 left, 64 centre, 127 right),
    /// heard at once.
    pub(crate) fn set_part_pan(&mut self, track: usize, part: usize, pan: u8) {
        if let Some(slot) = self
            .part_pans
            .get_mut(track)
            .and_then(|pans| pans.get_mut(part))
        {
            *slot = pan.min(127);
        }
    }

    /// Mutes or unmutes `part` of the song's drum track `track`, heard at once.
    pub(crate) fn set_part_mute(&mut self, track: usize, part: usize, muted: bool) {
        if let Some(slot) = self
            .part_mutes
            .get_mut(track)
            .and_then(|mutes| mutes.get_mut(part))
        {
            *slot = muted;
        }
    }

    /// Soloes or un-soloes `part` of the song's drum track `track`, heard at once.
    pub(crate) fn set_part_solo(&mut self, track: usize, part: usize, soloed: bool) {
        if let Some(slot) = self
            .part_solos
            .get_mut(track)
            .and_then(|solos| solos.get_mut(part))
        {
            *slot = soloed;
        }
    }

    /// Gives the master the chain `chain` (`None`: none) with its knob values. Returns the
    /// chain it replaces, to be freed off the audio thread.
    pub(crate) fn set_master_chain(
        &mut self,
        chain: Option<Box<Chain>>,
        knobs: ChainKnobs,
    ) -> Option<Box<Chain>> {
        let mut chain = chain;
        if let Some(chain) = &mut chain {
            chain.set_settings(&knobs.settings);
            chain.set_output_db(knobs.output_db);
        }
        std::mem::replace(&mut self.master_chain, chain)
    }

    /// New knob values for the master's chain, heard at once.
    pub(crate) fn set_master_chain_settings(&mut self, knobs: ChainKnobs) {
        if let Some(chain) = &mut self.master_chain {
            chain.set_settings(&knobs.settings);
            chain.set_output_db(knobs.output_db);
        }
    }

    /// Gives `bus` the chain `chain` (`None`: none) with its knob values. Returns the
    /// chain it replaces, to be freed off the audio thread.
    pub(crate) fn set_bus(
        &mut self,
        bus: Bus,
        chain: Option<Box<Chain>>,
        knobs: ChainKnobs,
    ) -> Option<Box<Chain>> {
        let mut chain = chain;
        if let Some(chain) = &mut chain {
            chain.set_settings(&knobs.settings);
            chain.set_output_db(knobs.output_db);
        }
        let state = self.buses.get_mut(bus.index())?;
        std::mem::replace(&mut state.chain, chain)
    }

    /// New knob values, level and mute for `bus`, heard at once.
    pub(crate) fn set_bus_settings(&mut self, bus: Bus, knobs: ChainKnobs, level: u8, muted: bool) {
        let Some(state) = self.buses.get_mut(bus.index()) else {
            return;
        };
        state.mix = (level.min(127), muted);
        if let Some(chain) = &mut state.chain {
            chain.set_settings(&knobs.settings);
            chain.set_output_db(knobs.output_db);
        }
    }

    /// Whether the strips' own sound goes to the output (`true`, a mix) or is left out so
    /// only the buses' returns are written (`false`, a bus stem). The sends and the meters
    /// work either way.
    pub(crate) fn set_dry(&mut self, dry: bool) {
        self.dry = dry;
    }

    /// Gives the song's drum track `track` its room (`None`: no room). Returns the chain it
    /// replaces, to be freed off the audio thread.
    pub(crate) fn set_track_room(
        &mut self,
        track: usize,
        chain: Option<Box<Chain>>,
    ) -> Option<Box<Chain>> {
        self.rooms
            .get_mut(track)
            .and_then(|slot| std::mem::replace(slot, chain))
    }

    /// The song's drum kit `track` sends `value` (0-127) of the whole kit into its room.
    pub(crate) fn set_track_room_send(&mut self, track: usize, value: u8) {
        if let Some(send) = self.room_sends.get_mut(track) {
            *send = value.min(127);
        }
    }

    /// New knob values for the song's drum kit `track`'s room, heard at once.
    pub(crate) fn set_track_room_settings(&mut self, track: usize, knobs: ChainKnobs) {
        if let Some(chain) = self.rooms.get_mut(track).and_then(Option::as_mut) {
            chain.set_settings(&knobs.settings);
            chain.set_output_db(knobs.output_db);
        }
    }

    /// The song's drum part `part` of track `track` sends `value` (0-127) into the kit's
    /// room.
    pub(crate) fn set_part_room(&mut self, track: usize, part: usize, value: u8) {
        if let Some(slot) = self
            .part_rooms
            .get_mut(track)
            .and_then(|rooms| rooms.get_mut(part))
        {
            *slot = value.min(127);
        }
    }

    /// Sets the input trim of the song's track `track`, in dB (0: as recorded), before its
    /// chain: how hard an amp or a compressor is driven.
    pub(crate) fn set_trim(&mut self, track: usize, db: f32) {
        if let Some(trim) = self.trim_db.get_mut(track) {
            *trim = if db.is_finite() {
                db.clamp(-24.0, 24.0)
            } else {
                0.0
            };
        }
    }

    /// The song's track `track` sends `value` (0-127) into the compressor bus.
    pub(crate) fn set_comp_send(&mut self, track: usize, value: u8) {
        if let Some(send) = self.comp_sends.get_mut(track) {
            *send = value.min(127);
        }
    }

    /// Mixes `frames` (at most [`BLOCK`]) of the synthesizer's channels (already rendered
    /// into [`Mixer::channel_buffers`]) and of `strings` into `left` and `right`
    /// (overwritten).
    pub(crate) fn mix(
        &mut self,
        frames: usize,
        strings: &impl Strings,
        drums: &dyn DrumParts,
        left: &mut [f32],
        right: &mut [f32],
    ) {
        let frames = frames.min(BLOCK).min(left.len()).min(right.len());
        let (Some(left), Some(right)) = (left.get_mut(..frames), right.get_mut(..frames)) else {
            return;
        };
        self.empty(left, right);
        // Channels no strip owns go straight out (never into a bus stem); what a track
        // that just left still sounds there fades.
        if self.dry {
            for ((channel, from), leaving) in
                self.channels.iter().enumerate().zip(&mut self.leaving)
            {
                if self.channel_strip.get(channel).copied().flatten().is_none() {
                    leaving.add(from, left, right, self.fade_frames);
                }
            }
        }
        self.settle_latency(strings);
        // The one track whose live spectrum the interface asked for (a new one starts
        // from silence).
        self.spectrum.follow(self.meters.spectrum_target());
        let target = self.spectrum.target();
        let mut target_fed = false;
        let mut sound = StripSound::default();
        for position in 0..self.count {
            target_fed |= self.mix_strip(position, frames, strings, drums, &mut sound);
            self.add_strip(&sound, left, right);
        }
        if target.is_some() && !target_fed {
            // The asked-for track is not among the strips at all: it is muted (or not
            // soloed) and the sequence leaves it out, so no strip can feed its graph.
            // Nothing of it is playing: go dark at once instead of leaving the last
            // picture (or another track's sound) on screen.
            self.spectrum.reset();
            self.meters.publish_spectrum(self.spectrum.bands());
        }
        self.finish(frames, left, right);
    }

    /// Silences `left`, `right` and what the buses get, before the strips are added.
    fn empty(&mut self, left: &mut [f32], right: &mut [f32]) {
        left.fill(0.0);
        right.fill(0.0);
        for bus in &mut self.buses {
            for side in &mut bus.input {
                side.fill(0.0);
            }
        }
    }

    /// Works out how late the strips and the buses come out this block.
    pub(crate) fn settle_latency(&mut self, strings: &impl Strings) {
        // Every strip comes out as late as the latest plugin's track (the click as well:
        // see `latency`).
        let latency = self
            .strips
            .iter()
            .take(self.count)
            .enumerate()
            .map(|(position, _)| {
                // Of all its mixes, so the song does not shift when a kit changes.
                let mixes = self.kit_mixes.iter().enumerate();
                let mixes = mixes.filter(|(_, owner)| **owner == Some(position));
                mixes
                    .map(|(mix, _)| {
                        self.tones
                            .latency(mix)
                            .saturating_add(self.part_latency(mix))
                    })
                    .fold(self.track_latency(position, strings), u32::max)
            })
            .max()
            .unwrap_or(0);
        self.latency = crate::compensation::limited(usize::try_from(latency).unwrap_or(usize::MAX));
        // A bus's plugin hands its return back late: the dry mix and the other buses wait
        // for the latest.
        self.bus_latency = crate::compensation::limited(
            self.buses
                .iter()
                .filter_map(|bus| bus.chain.as_deref())
                .map(|chain| chain.latency() as usize)
                .max()
                .unwrap_or(0),
        );
        self.meters
            .set_compensation(u32::try_from(self.latency()).unwrap_or(u32::MAX));
    }

    /// Adds one strip's sound to the mix, and what it sends to the buses.
    fn add_strip(&mut self, sound: &StripSound, left: &mut [f32], right: &mut [f32]) {
        if self.dry {
            sound.add_dry(left, right);
        }
        for bus in Bus::ALL {
            if let Some(state) = self.buses.get_mut(bus.index()) {
                sound.add_sent(bus, &mut state.input);
            }
        }
    }

    /// [`Self::mix`] of strips other engines worked out (`sounds`, in the strips' order).
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn mix_strips<'a>(
        &mut self,
        frames: usize,
        strings: &impl Strings,
        sounds: impl Iterator<Item = &'a StripSound>,
        left: &mut [f32],
        right: &mut [f32],
    ) {
        let frames = frames.min(BLOCK).min(left.len()).min(right.len());
        let (Some(left), Some(right)) = (left.get_mut(..frames), right.get_mut(..frames)) else {
            return;
        };
        self.empty(left, right);
        self.settle_latency(strings);
        for sound in sounds {
            self.add_strip(sound, left, right);
        }
        self.finish(frames, left, right);
    }

    /// The strips in their order: whether each is a drum kit.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn strip_drums(&self) -> impl Iterator<Item = bool> {
        self.strips.iter().take(self.count).map(|strip| strip.drums)
    }

    /// Which buses another engine runs for this one's strips ([`Bus::ALL`]'s order).
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn set_buses_elsewhere(&mut self, on: [bool; 3]) {
        self.buses_elsewhere = on;
    }

    /// Everything after the strips: the buses, the song's loudness and the master's chain.
    fn finish(&mut self, frames: usize, left: &mut [f32], right: &mut [f32]) {
        if self.bus_latency > 0 || self.dry_delay.holds(crate::compensation::MAX_COMPENSATION) {
            self.dry_delay.process(left, right, self.bus_latency);
        }
        for bus in Bus::ALL {
            self.mix_bus(bus, frames, left, right);
        }
        // The song's loudness gain comes first, so the master's compressor hears every
        // song at about the same level.
        self.apply_loudness(left, right);
        // The master's chain hears the sum of the tracks and buses (never the metronome's
        // click: that is added after this, so a limiter here does not pump with it).
        if let Some(chain) = &mut self.master_chain {
            let sounding = peak_of(left) > 0.0 || peak_of(right) > 0.0;
            if sounding || chain.ringing() {
                chain.process_stereo(left, right);
            }
        }
    }

    /// Mixes the lanes of `position` into `work_left`/`work_right`: the SoundFont's
    /// channels for the track, then each modelled or plugin lane through its own chain,
    /// trim and latency line. Feed the buses per sound while their signals are separate.
    #[allow(clippy::too_many_arguments)]
    fn mix_lanes(
        tones: &mut TrackTones,
        sends: &mut Sends<'_>,
        lane_delays: &mut [Delay],
        soundfont_delay: Option<&mut Delay>,
        trim_db: &[f32],
        channels: &[[[f32; BLOCK]; 2]; CHANNELS],
        channel_strip: &[Option<usize>; CHANNELS],
        latency: usize,
        position: usize,
        song_track: usize,
        frames: usize,
        strings: &impl Strings,
        include_soundfont: bool,
        work_left: &mut [f32],
        work_right: &mut [f32],
    ) {
        work_left.fill(0.0);
        work_right.fill(0.0);
        if include_soundfont {
            for (channel, [from_left, from_right]) in channels.iter().enumerate() {
                if channel_strip.get(channel).copied().flatten() == Some(position) {
                    add(work_left, from_left);
                    add(work_right, from_right);
                }
            }
            // The SoundFont's part of the track goes through the track's own trim.
            let trim = trim_db.get(song_track).copied().unwrap_or(0.0);
            if trim.abs() > 1e-3 {
                let gain = 10.0_f32.powf(trim / 20.0);
                for sample in work_left.iter_mut().chain(work_right.iter_mut()) {
                    *sample *= gain;
                }
            }
            if latency > 0
                && let Some(delay) = soundfont_delay
            {
                delay.process(work_left, work_right, latency);
            }
            sends.feed(work_left, work_right, None, song_track, 0);
        }
        for &(slot, lane) in strings.slots_of(position) {
            let source = strings.output(slot);
            let mut left = [0.0_f32; BLOCK];
            let mut right = [0.0_f32; BLOCK];
            for (index, sample) in source.iter().take(frames.min(BLOCK)).enumerate() {
                if let (Some(l), Some(r)) = (left.get_mut(index), right.get_mut(index)) {
                    *l = *sample;
                    *r = *sample;
                }
            }
            let (Some(left), Some(right)) = (left.get_mut(..frames), right.get_mut(..frames))
            else {
                continue;
            };
            Self::mix_lane_buffer(
                tones,
                sends,
                lane_delays,
                trim_db,
                latency,
                lane,
                left,
                right,
                strings,
            );
            add(work_left, left);
            add(work_right, right);
        }
        for &lane in strings.instrument_lanes(position) {
            let Some((source_left, source_right)) = strings.instrument_output(lane) else {
                continue;
            };
            let mut left = [0.0_f32; BLOCK];
            let mut right = [0.0_f32; BLOCK];
            for index in 0..frames.min(BLOCK) {
                if let (Some(l), Some(r), Some(sl), Some(sr)) = (
                    left.get_mut(index),
                    right.get_mut(index),
                    source_left.get(index),
                    source_right.get(index),
                ) {
                    *l = *sl;
                    *r = *sr;
                }
            }
            let (Some(left), Some(right)) = (left.get_mut(..frames), right.get_mut(..frames))
            else {
                continue;
            };
            Self::mix_lane_buffer(
                tones,
                sends,
                lane_delays,
                trim_db,
                latency,
                lane,
                left,
                right,
                strings,
            );
            add(work_left, left);
            add(work_right, right);
        }
    }

    /// Runs one lane's buffer through its trim, chain and latency line.
    #[allow(clippy::too_many_arguments)]
    fn mix_lane_buffer(
        tones: &mut TrackTones,
        sends: &mut Sends<'_>,
        lane_delays: &mut [Delay],
        trim_db: &[f32],
        latency: usize,
        lane: usize,
        left: &mut [f32],
        right: &mut [f32],
        strings: &impl Strings,
    ) {
        let trim = trim_db.get(lane).copied().unwrap_or(0.0);
        if trim.abs() > 1e-3 {
            let gain = 10.0_f32.powf(trim / 20.0);
            for sample in left.iter_mut().chain(right.iter_mut()) {
                *sample *= gain;
            }
        }
        // Silent and its tail over, it rests, as the chain of a track with one sound does.
        let sounding = peak_of(left) > 0.0 || peak_of(right) > 0.0;
        if let Some(chain) = tones.chain(lane)
            && (sounding || chain.ringing())
        {
            chain.process_in_place(left, right, true);
        }
        let own = tones
            .latency(lane)
            .saturating_add(strings.lane_latency(lane));
        let wait = latency.saturating_sub(usize::try_from(own).unwrap_or(usize::MAX));
        if let Some(delay) = lane_delays.get_mut(lane) {
            delay.process(left, right, wait);
        }
        sends.feed(left, right, tones.chain(lane), lane, wait);
    }

    /// One strip's block into `sound`: its own sound and its sends into the buses. Returns
    /// whether it fed the live spectrum the interface asked for.
    pub(crate) fn mix_strip(
        &mut self,
        position: usize,
        frames: usize,
        strings: &impl Strings,
        drums: &dyn DrumParts,
        sound: &mut StripSound,
    ) -> bool {
        sound.clear();
        let Some(strip) = self.strips.get(position).copied() else {
            return false;
        };
        // Every sound of the track follows its wah signs.
        self.tones.set_wah_sign(strip.mix, strip.wah);
        let modelled = strings.slots_of(position).iter().map(|&(_, lane)| lane);
        for lane in modelled.chain(strings.instrument_lanes(position).iter().copied()) {
            self.tones.set_wah_sign(lane, strip.wah);
        }
        // How late this strip's sound is (for the compensation after its chain), and for a
        // kit, how long its parts wait for their latest part (a part plugin's latency).
        let own_latency =
            usize::try_from(self.track_latency(position, strings)).unwrap_or(usize::MAX);
        let kit_latency = if strip.drums {
            crate::compensation::limited(
                usize::try_from(self.part_latency(strip.mix)).unwrap_or(usize::MAX),
            )
        } else {
            0
        };
        let kit_slot = if strip.drums {
            self.kit_slot(strip.song_track, kit_latency)
        } else {
            None
        };
        // The kits it played before ring out through their own mixes.
        let mut leaving = [[0.0_f32; BLOCK]; 2];
        let left_behind = strip.drums && self.ring_out(position, frames, &mut leaving);
        let [work_left, work_right] = &mut self.work;
        let (Some(work_left), Some(work_right)) =
            (work_left.get_mut(..frames), work_right.get_mut(..frames))
        else {
            return false;
        };
        // What the interface asked to see: this track, and whether it is one part of a
        // kit's chain rather than the track's own. `part_fed` keeps the track's later feed
        // from overwriting what the part already sent.
        let spectrum_target = self.spectrum.target() == Some(strip.song_track);
        let spectrum_part = if spectrum_target && strip.drums {
            self.meters.spectrum_part()
        } else {
            None
        };
        let spectrum_place = if spectrum_target {
            self.meters.spectrum_place()
        } else {
            None
        };
        let mut part_fed = false;
        // Whether this strip fed the asked-for spectrum this block.
        let mut fed = false;
        // The source: the strings (mono), the channels the track plays on (stereo), or -
        // for a drum track - its channel's parts, each through its own chain, summed.
        let mut part_reduction = 0.0_f32;
        // A drum track whose channel another drum track owns (both had to share channel 10:
        // more tracks than channels) gets nothing of its own, as any shared channel.
        let owns_channel =
            self.channel_strip.get(strip.channel).copied().flatten() == Some(position);
        // A plugin instrument's sound first, a drum kit's too: the plugin is the whole kit
        // (its own parts and mixer), then the track's chain and fader (2026-12-02: a drum
        // track's SoundFont parts came first, and Groove Agent there was never heard).
        // With several sounds, only while the one with the plugin plays.
        let plugin_drums = strip.drums && strings.instrument_lanes(position).contains(&strip.mix);
        let lanes = strings.separate_lanes(position) && (!strip.drums || plugin_drums);
        let level_gain = glide_level(strip.level_gain, strip.level);
        if let Some(strip) = self.strips.get_mut(position) {
            strip.level_gain = level_gain;
        }
        let gain = volume_gain(strip.volume) * level_gain;
        let (to_left, to_right) = pan_gains(strip.pan);
        let mut on = self.buses_elsewhere;
        for (on, bus) in on.iter_mut().zip(&self.buses) {
            *on |= bus.chain.is_some();
        }
        let mut sends = Sends {
            sound: &mut *sound,
            on,
            delays: &mut self.send_delays,
            levels: [
                strip.reverb,
                self.comp_sends.get(strip.song_track).copied().unwrap_or(0),
                strip.chorus,
            ],
            gain: [gain * to_left, gain * to_right],
        };
        let stereo = if lanes {
            Self::mix_lanes(
                &mut self.tones,
                &mut sends,
                &mut self.lane_delays,
                self.compensation.get_mut(position),
                &self.trim_db,
                &self.channels,
                &self.channel_strip,
                self.latency,
                position,
                strip.song_track,
                frames,
                strings,
                !plugin_drums,
                work_left,
                work_right,
            );
            true
        } else if strip.drums && !owns_channel {
            work_left.fill(0.0);
            work_right.fill(0.0);
            true
        } else if strip.drums {
            let channel = strip.channel;
            let [sum_left, sum_right] = &mut self.parts_work;
            let (Some(sum_left), Some(sum_right)) =
                (sum_left.get_mut(..frames), sum_right.get_mut(..frames))
            else {
                return false;
            };
            sum_left.fill(0.0);
            sum_right.fill(0.0);
            // A soloed part silences the kit's other parts.
            let any_solo = self
                .part_solos
                .get(strip.mix)
                .is_some_and(|solos| solos.iter().any(|solo| *solo));
            for part in 0..PARTS {
                let level = self
                    .part_levels
                    .get(strip.mix)
                    .and_then(|levels| levels.get(part))
                    .copied()
                    .unwrap_or(127)
                    .min(127);
                let muted = self
                    .part_mutes
                    .get(strip.mix)
                    .and_then(|mutes| mutes.get(part))
                    .copied()
                    .unwrap_or(false);
                let soloed = self
                    .part_solos
                    .get(strip.mix)
                    .and_then(|solos| solos.get(part))
                    .copied()
                    .unwrap_or(false);
                let audible = !muted && (!any_solo || soloed);
                for (work, sample) in work_left.iter_mut().zip(
                    drums
                        .part(channel, part, 0)
                        .iter()
                        .chain(std::iter::repeat(&0.0)),
                ) {
                    *work = *sample;
                }
                for (work, sample) in work_right.iter_mut().zip(
                    drums
                        .part(channel, part, 1)
                        .iter()
                        .chain(std::iter::repeat(&0.0)),
                ) {
                    *work = *sample;
                }
                // A part that is silent with its chain's tail over is not run (a kit has
                // six parts, and most of them rest most of the time), as a strip's chain.
                let hit = peak_of(work_left) > 0.0 || peak_of(work_right) > 0.0;
                let selected = spectrum_part == Some(part);
                let chain = self
                    .part_chains
                    .get_mut(strip.mix)
                    .and_then(|parts| parts.get_mut(part))
                    .and_then(Option::as_mut);
                let run = chain.as_ref().is_some_and(|chain| hit || chain.ringing());
                if let Some(chain) = chain {
                    chain.set_probe(if selected { spectrum_place } else { None });
                    if run {
                        chain.process_in_place(work_left, work_right, true);
                        part_reduction = part_reduction.min(chain.take_gain_reduction());
                    }
                    // The part's own chain output, or exactly the input of its Spectrum
                    // block (silence when that place was not reached this run).
                    if selected && run && spectrum_place.is_some() {
                        match chain.probe() {
                            Some((left, right)) => {
                                feed_spectrum(&mut self.spectrum, &self.meters, left, right);
                            }
                            None => {
                                let silence = [0.0_f32; BLOCK];
                                let silence = silence.get(..frames).unwrap_or_default();
                                feed_spectrum(&mut self.spectrum, &self.meters, silence, silence);
                            }
                        }
                        part_fed = true;
                        fed = true;
                    }
                }
                if selected {
                    if !part_fed {
                        feed_spectrum(&mut self.spectrum, &self.meters, work_left, work_right);
                        fed = true;
                    }
                    part_fed = true;
                }
                if let Some(delay) = kit_slot
                    .and_then(|slot| self.kit_delays.get_mut(slot))
                    .and_then(|delays| delays.get_mut(part))
                {
                    let own = self
                        .part_chains
                        .get(strip.mix)
                        .and_then(|parts| parts.get(part))
                        .and_then(Option::as_deref)
                        .map_or(0, |chain| chain.latency() as usize);
                    delay.process(work_left, work_right, kit_latency.saturating_sub(own));
                }
                // The level, and the pan (the part is stereo already: centre leaves it as
                // it is).
                let pan = self
                    .part_pans
                    .get(strip.mix)
                    .and_then(|pans| pans.get(part))
                    .copied()
                    .unwrap_or(64);
                place_part(work_left, work_right, level, pan);
                // Its Room send, after the level and pan: into the kit's one shared room.
                let room_send = self
                    .part_rooms
                    .get(strip.mix)
                    .and_then(|rooms| rooms.get(part))
                    .copied()
                    .unwrap_or(0)
                    .min(127);
                if audible
                    && room_send > 0
                    && let Some([room_left, room_right]) = self.room_input.get_mut(strip.mix)
                {
                    let send = f32::from(room_send) / 127.0;
                    for (index, (l, r)) in work_left.iter().zip(work_right.iter()).enumerate() {
                        if let (Some(into_l), Some(into_r)) =
                            (room_left.get_mut(index), room_right.get_mut(index))
                        {
                            *into_l += l * send;
                            *into_r += r * send;
                        }
                    }
                }
                // The part's meter, after its chain, level and mute.
                let fall = self.ballistics;
                let peak = self
                    .part_peaks
                    .get_mut(strip.song_track)
                    .and_then(|peaks| peaks.get_mut(part))
                    .map(|peak| {
                        let (left, right) = if audible {
                            (peak_of(work_left), peak_of(work_right))
                        } else {
                            (0.0, 0.0)
                        };
                        peak.update(left, right, fall);
                        *peak
                    });
                if let Some(peak) = peak {
                    self.meters
                        .publish(Which::Part(strip.song_track, part), peak);
                }
                if !audible {
                    continue;
                }
                add(sum_left, work_left);
                add(sum_right, work_right);
            }
            work_left.copy_from_slice(sum_left);
            work_right.copy_from_slice(sum_right);
            // The kit's own Room knob: the whole kit (after the parts' levels, before the
            // track's chain) into the same room.
            let kit_send = self
                .room_sends
                .get(strip.mix)
                .copied()
                .unwrap_or(0)
                .min(127);
            if kit_send > 0
                && let Some([room_left, room_right]) = self.room_input.get_mut(strip.mix)
            {
                let send = f32::from(kit_send) / 127.0;
                for (index, (l, r)) in work_left.iter().zip(work_right.iter()).enumerate() {
                    if let (Some(into_l), Some(into_r)) =
                        (room_left.get_mut(index), room_right.get_mut(index))
                    {
                        *into_l += l * send;
                        *into_r += r * send;
                    }
                }
            }
            // The kit's room: the parts' sends through one short shared room, its return
            // part of the kit (before the track's own chain and fader, so the kit's
            // processing and its sends hear it; a bus stem leaves only the dry sound out).
            if let Some(input) = self.room_input.get_mut(strip.mix) {
                let sent = {
                    let [left, right] = &*input;
                    left.iter().chain(right.iter()).any(|sample| *sample != 0.0)
                };
                let ringing = self
                    .rooms
                    .get(strip.mix)
                    .and_then(Option::as_ref)
                    .is_some_and(|chain| chain.ringing());
                if sent || ringing {
                    let mut room_left = *input.first().unwrap_or(&[0.0; BLOCK]);
                    let mut room_right = *input.get(1).unwrap_or(&[0.0; BLOCK]);
                    if let Some(chain) = self.rooms.get_mut(strip.mix).and_then(Option::as_mut)
                        && let (Some(left), Some(right)) =
                            (room_left.get_mut(..frames), room_right.get_mut(..frames))
                    {
                        chain.process_in_place(left, right, true);
                        add(work_left, left);
                        add(work_right, right);
                    }
                }
                input.fill([0.0; BLOCK]);
            }
            true
        } else if let Some(&(slot, _)) = strings.slots_of(position).first() {
            let output = strings.output(slot);
            for (work, sample) in work_left
                .iter_mut()
                .zip(output.iter().chain(std::iter::repeat(&0.0)))
            {
                *work = *sample;
            }
            false
        } else {
            work_left.fill(0.0);
            work_right.fill(0.0);
            for (channel, [from_left, from_right]) in self.channels.iter().enumerate() {
                if self.channel_strip.get(channel).copied().flatten() == Some(position) {
                    add(work_left, from_left);
                    add(work_right, from_right);
                }
            }
            true
        };
        // A mono source (the strings) feeds both sides alike. The shared work buffer keeps
        // the last strip's right channel otherwise, and a silent modelled track would then
        // show leftover sound in its input meter and its live spectrum.
        if !stereo {
            work_right.copy_from_slice(work_left);
        }
        // The input trim, before the chain (and its meter, so the amp's drive can be set
        // by how hard the input hits it).
        let trim = if lanes {
            0.0
        } else {
            self.trim_db.get(strip.mix).copied().unwrap_or(0.0)
        };
        let trim_gain = if trim.abs() > 1e-3 {
            10.0_f32.powf(trim / 20.0)
        } else {
            1.0
        };
        if (trim_gain - 1.0).abs() > 1e-6 {
            for sample in work_left.iter_mut().chain(work_right.iter_mut()) {
                *sample *= trim_gain;
            }
        }
        // Its input meter: what reaches the chain, after the trim.
        let fall = self.ballistics;
        if strip.song_track < MAX_TONES
            && let Some(strip) = self.strips.get_mut(position)
        {
            strip
                .input_peak
                .update(peak_of(work_left), peak_of(work_right), fall);
            let peak = strip.input_peak;
            let track = strip.song_track;
            self.meters.publish(Which::Input(track), peak);
        }
        let sounding = peak_of(work_left) > 0.0 || (stereo && peak_of(work_right) > 0.0);
        // This strip waits for the latest plugin's track: the rest of the latency.
        let own = own_latency;
        // Separate lanes have already waited for the latest track.
        let wait = if lanes {
            0
        } else {
            self.latency.saturating_sub(own)
        };
        let held = self
            .compensation
            .get(position)
            .is_some_and(|delay| delay.holds(wait));
        let chain = if lanes {
            None
        } else {
            self.tones.chain(strip.mix)
        };
        let ringing = chain.as_ref().is_some_and(|chain| chain.ringing());
        if !sounding
            && !ringing
            && !held
            && !left_behind
            && (lanes || !sends.holds(strip.song_track, self.latency))
        {
            // A resting track feeds silence, so its spectrum falls like its meters.
            if spectrum_target && !part_fed {
                feed_spectrum(&mut self.spectrum, &self.meters, work_left, work_right);
                fed = true;
            }
            self.settle_meter(position, 0.0, 0.0, 0.0);
            self.settle_chain_output(position);
            return fed;
        }
        let reduction = match chain {
            Some(chain) => {
                // The track's own chain asks for the place only when the display is for
                // this chain (not one part of a kit, which fed itself above).
                let probing = spectrum_target && spectrum_part.is_none();
                chain.set_probe(if probing { spectrum_place } else { None });
                chain.process_in_place(work_left, work_right, stereo);
                if probing {
                    // Exactly the signal reaching the asked-for place: the probe before
                    // that block. A place that was not reached this run has no signal, so
                    // the graph shows silence rather than the chain's output (a different
                    // point in the chain).
                    match spectrum_place {
                        Some(_) => match chain.probe() {
                            Some((left, right)) => {
                                feed_spectrum(&mut self.spectrum, &self.meters, left, right);
                            }
                            None => {
                                let silence = [0.0_f32; BLOCK];
                                let silence = silence.get(..frames).unwrap_or_default();
                                feed_spectrum(&mut self.spectrum, &self.meters, silence, silence);
                            }
                        },
                        None => {
                            feed_spectrum(&mut self.spectrum, &self.meters, work_left, work_right);
                        }
                    }
                    fed = true;
                }
                chain.take_gain_reduction().min(part_reduction)
            }
            None => {
                if !stereo {
                    work_right.copy_from_slice(work_left);
                }
                if spectrum_target && !part_fed {
                    feed_spectrum(&mut self.spectrum, &self.meters, work_left, work_right);
                    fed = true;
                }
                part_reduction
            }
        };
        if left_behind {
            let [left, right] = &leaving;
            add(work_left, left);
            add(work_right, right);
        }
        if let Some(delay) = self.compensation.get_mut(position)
            && (wait > 0 || held)
        {
            delay.process(work_left, work_right, wait);
        }
        // What leaves the chain (and its output level), before the fader and pan: its own
        // meter, for setting the chain's output.
        let (chain_peak, track) = match self.strips.get_mut(position) {
            Some(strip) => {
                strip
                    .output_peak
                    .update(peak_of(work_left), peak_of(work_right), self.ballistics);
                (strip.output_peak, strip.song_track)
            }
            None => (Peak::default(), usize::MAX),
        };
        if track < MAX_TONES {
            self.meters.publish(Which::ChainOutput(track), chain_peak);
        }
        if !lanes {
            sends.feed(
                work_left,
                work_right,
                self.tones.chain(strip.mix),
                strip.song_track,
                wait,
            );
        }
        let [left, right] = sound.dry_mut();
        let (mut peak_left, mut peak_right) = (0.0_f32, 0.0_f32);
        for ((l, r), (wl, wr)) in left
            .iter_mut()
            .zip(right.iter_mut())
            .zip(work_left.iter().zip(work_right.iter()))
        {
            let (out_l, out_r) = (wl * gain * to_left, wr * gain * to_right);
            *l = out_l;
            *r = out_r;
            peak_left = peak_left.max(out_l.abs());
            peak_right = peak_right.max(out_r.abs());
        }
        self.settle_meter(position, peak_left, peak_right, reduction);
        fed
    }

    /// The tails of the kit mixes strip `position` played before the one in force: their
    /// parts, rooms and chains go on with silence until they are over, and are added to
    /// `into`. Whether there was one.
    fn ring_out(&mut self, position: usize, frames: usize, into: &mut [[f32; BLOCK]; 2]) -> bool {
        let Some(playing) = self.strips.get(position).map(|strip| strip.mix) else {
            return false;
        };
        let mut rang = false;
        for mix in 0..MAX_TONES {
            if mix == playing || self.kit_mixes.get(mix).copied().flatten() != Some(position) {
                continue;
            }
            let mut sum = [[0.0_f32; BLOCK]; 2];
            let mut sounds = false;
            let [sum_left, sum_right] = &mut sum;
            let chains = self.part_chains.get_mut(mix).into_iter().flatten();
            for (part, chain) in chains.enumerate() {
                let Some(chain) = chain.as_mut().filter(|chain| chain.ringing()) else {
                    continue;
                };
                let setting = |of: &[[u8; PARTS]; MAX_TONES], other: u8| {
                    let own = of.get(mix).and_then(|parts| parts.get(part));
                    own.copied().unwrap_or(other).min(127)
                };
                let mut tail = [[0.0_f32; BLOCK]; 2];
                let [left, right] = &mut tail;
                let (Some(left), Some(right)) = (left.get_mut(..frames), right.get_mut(..frames))
                else {
                    continue;
                };
                chain.process_in_place(left, right, true);
                let muted = self.part_mutes.get(mix).and_then(|mutes| mutes.get(part));
                if muted == Some(&true) {
                    continue;
                }
                let level = setting(&self.part_levels, 127);
                place_part(left, right, level, setting(&self.part_pans, 64));
                let send = f32::from(setting(&self.part_rooms, 0)) / 127.0;
                if send > 0.0
                    && let Some(input) = self.room_input.get_mut(mix)
                {
                    for (input, tail) in input.iter_mut().zip([&*left, &*right]) {
                        for (into, sample) in input.iter_mut().zip(tail) {
                            *into += sample * send;
                        }
                    }
                }
                add(sum_left, left);
                add(sum_right, right);
                sounds = true;
            }
            let (Some(sum_left), Some(sum_right)) =
                (sum_left.get_mut(..frames), sum_right.get_mut(..frames))
            else {
                continue;
            };
            if let Some(input) = self.room_input.get_mut(mix) {
                let [left, right] = input;
                let room = self.rooms.get_mut(mix).and_then(Option::as_mut);
                if let Some(room) = room.filter(|room| sounds || room.ringing())
                    && let (Some(left), Some(right)) =
                        (left.get_mut(..frames), right.get_mut(..frames))
                {
                    room.process_in_place(left, right, true);
                    add(sum_left, left);
                    add(sum_right, right);
                    sounds = true;
                }
                input.fill([0.0; BLOCK]);
            }
            let trim = self.trim_db.get(mix).copied().unwrap_or(0.0);
            let gain = 10.0_f32.powf(trim / 20.0);
            if sounds && trim.abs() > 1e-3 {
                for sample in sum_left.iter_mut().chain(sum_right.iter_mut()) {
                    *sample *= gain;
                }
            }
            if let Some(chain) = self.tones.chain(mix)
                && (sounds || chain.ringing())
            {
                chain.process_in_place(sum_left, sum_right, true);
                sounds = true;
            }
            if sounds {
                let [left, right] = &mut *into;
                add(left, sum_left);
                add(right, sum_right);
                rang = true;
            }
        }
        rang
    }

    /// Silences the chain-output meter of strip `position` (its chain is not running).
    fn settle_chain_output(&mut self, position: usize) {
        let fall = self.ballistics;
        if let Some(strip) = self.strips.get_mut(position) {
            strip.output_peak.update(0.0, 0.0, fall);
            let peak = strip.output_peak;
            let track = strip.song_track;
            if track < MAX_TONES {
                self.meters.publish(Which::ChainOutput(track), peak);
            }
        }
    }

    /// The meter of strip `position` after a block with these peaks and its chain's
    /// deepest gain reduction (dB).
    fn settle_meter(&mut self, position: usize, left: f32, right: f32, reduction: f32) {
        let fall = self.ballistics;
        let Some(strip) = self.strips.get_mut(position) else {
            return;
        };
        strip.peak.update(left, right, fall);
        let track = strip.song_track;
        if track < MAX_TONES {
            self.meters.publish(Which::Track(track), strip.peak);
            if let Some(needle) = self.needles.get_mut(track) {
                needle.update(reduction, fall);
                self.meters.publish_reduction(Some(track), *needle);
            }
        }
    }

    /// Runs `bus` (a reverb rings on after the sends stop) and adds it to the mix.
    fn mix_bus(&mut self, bus: Bus, frames: usize, left: &mut [f32], right: &mut [f32]) {
        let fall = self.ballistics;
        let which = match bus {
            Bus::Reverb => Which::Reverb,
            Bus::Compressor => Which::Compressor,
            Bus::Chorus => Which::Chorus,
        };
        let Some(state) = self.buses.get_mut(bus.index()) else {
            return;
        };
        let [in_left, in_right] = &state.input;
        let (in_left, in_right) = (
            in_left.get(..frames).unwrap_or_default(),
            in_right.get(..frames).unwrap_or_default(),
        );
        // Faded out: the tail goes, and the bus comes back with what is sent from now on.
        if state.hush.faded(self.fade_frames) {
            if let Some(chain) = &mut state.chain {
                chain.reset();
            }
            if let Some(delay) = self.bus_delays.get_mut(bus.index()) {
                delay.clear();
            }
            state.hush = Hush::Up { waited: 0, at: 0 };
        }
        let sent = in_left
            .iter()
            .chain(in_right.iter())
            .any(|sample| sample.abs() > 1e-9);
        let mut reduction = 0.0;
        let played = match &mut state.chain {
            // Silent and its tail over: nothing to do (and it may rest).
            Some(chain) if sent || chain.ringing() => {
                let [out_left, out_right] = &mut state.output;
                let (out_left, out_right) = (
                    out_left.get_mut(..frames).unwrap_or_default(),
                    out_right.get_mut(..frames).unwrap_or_default(),
                );
                match bus {
                    // The reverb and the chorus hear the sends in mono and make them
                    // stereo; the compressor keeps both sides of the sends.
                    Bus::Reverb | Bus::Chorus => {
                        chain.process(in_left, out_left, out_right);
                    }
                    Bus::Compressor => {
                        out_left.copy_from_slice(in_left);
                        out_right.copy_from_slice(in_right);
                        chain.process_stereo(out_left, out_right);
                    }
                }
                reduction = chain.take_gain_reduction();
                true
            }
            _ => false,
        };
        // Held back to the latest bus (a bus plugin's latency), on until it is empty.
        let own = state
            .chain
            .as_deref()
            .map_or(0, |chain| chain.latency() as usize);
        let wait = self.bus_latency.saturating_sub(own);
        let mut played = played;
        if let Some(delay) = self.bus_delays.get_mut(bus.index())
            && wait > 0
            && (played || delay.holds(wait))
        {
            let [out_left, out_right] = &mut state.output;
            let (out_left, out_right) = (
                out_left.get_mut(..frames).unwrap_or_default(),
                out_right.get_mut(..frames).unwrap_or_default(),
            );
            if !played {
                out_left.fill(0.0);
                out_right.fill(0.0);
                played = true;
            }
            delay.process(out_left, out_right, wait);
        }
        let [out_left, out_right] = &mut state.output;
        if let (Some(l), Some(r)) = (out_left.get_mut(..frames), out_right.get_mut(..frames)) {
            // A plugin may still hand back what it was given before.
            let late = own.saturating_add(self.bus_latency);
            state.hush.apply(l, r, self.fade_frames, late);
        }
        let (mut peak_left, mut peak_right) = (0.0_f32, 0.0_f32);
        if played {
            let (level, muted) = state.mix;
            let gain = bus.return_gain(level, muted);
            let [out_left, out_right] = &state.output;
            for (((l, r), bl), br) in left
                .iter_mut()
                .zip(right.iter_mut())
                .zip(out_left.iter())
                .zip(out_right.iter())
            {
                let (out_l, out_r) = (bl * gain, br * gain);
                *l += out_l;
                *r += out_r;
                peak_left = peak_left.max(out_l.abs());
                peak_right = peak_right.max(out_r.abs());
            }
        }
        state.peak.update(peak_left, peak_right, fall);
        self.meters.publish(which, state.peak);
        if bus == Bus::Compressor {
            state.needle.update(reduction, fall);
            self.meters.publish_reduction(None, state.needle);
        }
    }

    /// Measures the finished mix (after the metronome is added).
    pub(crate) fn meter_master(&mut self, left: &[f32], right: &[f32]) {
        let fall = self.ballistics;
        self.master_peak.update(peak_of(left), peak_of(right), fall);
        self.meters.publish(Which::Master, self.master_peak);
    }
}

/// Feeds one block of the analysed signal to the spectrum, publishing it when the
/// analyser has a new picture.
fn feed_spectrum(spectrum: &mut SpectrumAnalyzer, meters: &Meters, left: &[f32], right: &[f32]) {
    if spectrum.push(left, right) {
        let bands = *spectrum.bands();
        meters.publish_spectrum(&bands);
    }
}

/// Adds `from` to `to`, sample by sample (as far as both reach).
fn add(to: &mut [f32], from: &[f32]) {
    for (to, from) in to.iter_mut().zip(from) {
        *to += from;
    }
}

#[cfg(test)]
#[path = "mixer_tests.rs"]
mod tests;
