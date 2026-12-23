//! Plugin instruments inside the synth engine (M24 step 5): the tracks whose
//! [`TrackEngine`] is `Plugin` and for which the app gave the engine an instrument are
//! played from the sequence's [`Performance`], note by note (with their bends as pitch
//! moves), by that instrument. Its stereo sound goes into the track's strip as the
//! SoundFont's channels or the modelled strings would, and the mixer makes up its latency.
//!
//! The instrument itself comes from outside this crate's wasm-clean core: [`Instrument`]
//! and [`InstrumentSource`] are implemented by the native plugin host
//! (`crate::plugin_block`). A track with `Plugin` as its engine but no instrument (plugins
//! off, the plugin missing, the browser) stays on the SoundFont.
//!
//! Nothing here allocates or waits while rendering: a [`Player`] is made off the audio
//! thread, with room for every note it tracks.

use std::sync::Arc;

use gscore_play::{MAX_LANES, Performance, PlayedNote, Sequence, TrackEngine};

use crate::chains::MAX_TONES;
use crate::synth::BLOCK;

/// Most performance tracks the mixer can play (each needs a strip).
const MAX_TRACKS: usize = 128;

/// What happens to a note an instrument plays.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum InstrumentEvent {
    /// It starts, at a velocity from 0 to 1.
    On { velocity: f32 },
    /// It ends.
    Off,
    /// Its pitch moves this many semitones from its key.
    Tuning { semitones: f32 },
}

/// One note event for an instrument.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InstrumentNote {
    /// The same from the note's start to its end, unique among the notes sounding.
    pub id: u32,
    /// The MIDI key.
    pub key: u8,
    pub event: InstrumentEvent,
}

/// One running instrument, for one track. Called on the audio thread: must not allocate,
/// wait on locks or panic.
pub trait Instrument: Send {
    /// Plays `note` `at` frames into the sound the next [`Self::process`] makes.
    fn note(&mut self, at: usize, note: InstrumentNote);
    /// Fills `left` and `right` (equally long) with the instrument's sound.
    fn process(&mut self, left: &mut [f32], right: &mut [f32]);
    /// How many frames late its sound comes out.
    fn latency(&self) -> u32 {
        0
    }
    /// Rendering offline (an export): it may wait for its sound.
    fn set_offline(&mut self, _offline: bool) {}
    /// Where the song is from the next block on.
    fn set_transport(&mut self, _transport: gscore_guitar::Transport) {}
}

/// What makes an instrument (a plugin and its settings).
pub trait InstrumentSource: Send + Sync {
    /// Identifies the instrument: two sources with the same key are the same one, and a
    /// track that has it need not get it again.
    fn key(&self) -> &str;
    /// A new instance at `sample_rate`. Called off the audio thread; may allocate and
    /// wait. `None` if it cannot be made (the track then stays on the SoundFont).
    fn instance(&self, sample_rate: u32) -> Option<Box<dyn Instrument>>;
}

/// Notes one track's instrument tracks at once; a further note ends the oldest.
const NOTES: usize = 64;
/// Live notes' ids (a monitored MIDI input) are apart from the sequence's.
const LIVE_IDS: u32 = 0x4000_0000;
/// A pitch move smaller than this (semitones) is not sent again.
const TUNING_STEP: f32 = 0.005;

/// A note sounding on an instrument.
#[derive(Debug, Clone, Copy)]
struct Sounding {
    note: PlayedNote,
    id: u32,
    /// The pitch move last sent.
    tuning: f32,
}

/// One track's instrument, with its notes and its sound this block.
pub struct Player {
    instrument: Box<dyn Instrument>,
    sounding: [Option<Sounding>; NOTES],
    next_id: u32,
    /// Where the next note starts: the oldest slot is taken when every slot sounds.
    next_slot: usize,
    output: [[f32; BLOCK]; 2],
}

impl std::fmt::Debug for Player {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Player").finish_non_exhaustive()
    }
}

impl Player {
    /// A player for `instrument` (made off the audio thread).
    pub fn new(instrument: Box<dyn Instrument>) -> Box<Self> {
        Box::new(Self {
            instrument,
            sounding: [None; NOTES],
            next_id: 1,
            next_slot: 0,
            output: [[0.0; BLOCK]; 2],
        })
    }

    /// Rendering offline (an export).
    pub fn set_offline(&mut self, offline: bool) {
        self.instrument.set_offline(offline);
    }

    /// How many frames late its sound comes out.
    pub fn latency(&self) -> u32 {
        self.instrument.latency()
    }

    fn start(&mut self, note: PlayedNote, tick: u64) {
        let slot = match self.sounding.iter().position(Option::is_none) {
            Some(free) => free,
            None => {
                let oldest = self.next_slot % NOTES;
                self.end(oldest);
                oldest
            }
        };
        self.next_slot = slot.saturating_add(1);
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1) % LIVE_IDS;
        let tuning = tuning_at(&note, tick);
        self.instrument.note(
            0,
            InstrumentNote {
                id,
                key: note.key.min(127),
                event: InstrumentEvent::On {
                    velocity: f32::from(note.velocity.min(127)) / 127.0,
                },
            },
        );
        if tuning.abs() >= TUNING_STEP {
            self.tune(id, note.key, tuning);
        }
        if let Some(place) = self.sounding.get_mut(slot) {
            *place = Some(Sounding { note, id, tuning });
        }
    }

    fn tune(&mut self, id: u32, key: u8, semitones: f32) {
        self.instrument.note(
            0,
            InstrumentNote {
                id,
                key: key.min(127),
                event: InstrumentEvent::Tuning { semitones },
            },
        );
    }

    fn end(&mut self, slot: usize) {
        if let Some(sounding) = self.sounding.get_mut(slot).and_then(Option::take) {
            self.instrument.note(
                0,
                InstrumentNote {
                    id: sounding.id,
                    key: sounding.note.key.min(127),
                    event: InstrumentEvent::Off,
                },
            );
        }
    }

    /// Ends every note (stop, pause, seek): they ring out with their release.
    fn end_all(&mut self) {
        for slot in 0..NOTES {
            self.end(slot);
        }
    }

    /// Ends the notes over at `tick` and moves the pitches of the others.
    fn follow_notes(&mut self, tick: u64) {
        for slot in 0..NOTES {
            let Some(sounding) = self.sounding.get(slot).copied().flatten() else {
                continue;
            };
            if tick >= sounding.note.end {
                self.end(slot);
                continue;
            }
            if sounding.note.pitch.is_some() {
                let tuning = tuning_at(&sounding.note, tick);
                if (tuning - sounding.tuning).abs() >= TUNING_STEP {
                    self.tune(sounding.id, sounding.note.key, tuning);
                    if let Some(Some(place)) = self.sounding.get_mut(slot) {
                        place.tuning = tuning;
                    }
                }
            }
        }
    }

    fn render(&mut self, frames: usize) {
        let [left, right] = &mut self.output;
        let (Some(left), Some(right)) = (left.get_mut(..frames), right.get_mut(..frames)) else {
            return;
        };
        left.fill(0.0);
        right.fill(0.0);
        self.instrument.process(left, right);
    }
}

/// How far `note`'s pitch has moved from its key at `tick`, in semitones.
fn tuning_at(note: &PlayedNote, tick: u64) -> f32 {
    note.pitch.map_or(0.0, |shape| {
        (shape.cents_at(tick.saturating_sub(note.start)) / 100.0) as f32
    })
}

/// The instruments of one synth engine, by the lane's engine key.
pub(crate) struct Instruments {
    players: Vec<Option<Box<Player>>>,
    /// The lane keys of each performance track that an instrument plays, for the mixer.
    lanes_by_track: [[usize; MAX_LANES]; MAX_TRACKS],
    lane_counts: [u8; MAX_TRACKS],
    /// The lane a live note on each performance track goes to (its first plugin lane).
    live_lane: [usize; MAX_TRACKS],
    /// The sequence the lanes were set up for (by address).
    sequence: usize,
    /// The next entry of the performance's `by_start` to start.
    cursor: usize,
    resync: bool,
    /// Whether the notes held where playback resumes are started again.
    restrike: bool,
}

impl std::fmt::Debug for Instruments {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Instruments")
            .field("lane_counts", &self.lane_counts)
            .finish_non_exhaustive()
    }
}

impl Instruments {
    pub(crate) fn new() -> Self {
        Self {
            players: (0..MAX_TONES).map(|_| None).collect(),
            lanes_by_track: [[usize::MAX; MAX_LANES]; MAX_TRACKS],
            lane_counts: [0; MAX_TRACKS],
            live_lane: [usize::MAX; MAX_TRACKS],
            sequence: 0,
            cursor: 0,
            resync: true,
            restrike: false,
        }
    }

    /// Gives the song's track `track` an instrument (`None`: none, the SoundFont plays it
    /// again). Returns the one it replaces, to be freed off the audio thread.
    pub(crate) fn set(&mut self, track: usize, player: Option<Box<Player>>) -> Option<Box<Player>> {
        let Some(place) = self.players.get_mut(track) else {
            return player;
        };
        let mut old = std::mem::replace(place, player);
        if let Some(old) = &mut old {
            old.end_all();
        }
        // The track's sequence notes start on the new instrument from the next note on.
        self.sequence = 0;
        old
    }

    /// Whether an instrument plays any lane of the sequence's track `position`.
    pub(crate) fn plays(&self, position: usize) -> bool {
        self.lane_counts.get(position).copied().unwrap_or(0) > 0
    }

    /// The lane keys of the performance track `position` that instruments play.
    pub(crate) fn lanes_of(&self, position: usize) -> &[usize] {
        let count = usize::from(self.lane_counts.get(position).copied().unwrap_or(0));
        self.lanes_by_track
            .get(position)
            .and_then(|lanes| lanes.get(..count))
            .unwrap_or_default()
    }

    /// The frames the instrument of the song's track `track` is late.
    pub(crate) fn latency(&self, track: usize) -> u32 {
        self.players
            .get(track)
            .and_then(Option::as_deref)
            .map_or(0, |player| player.instrument.latency())
    }

    /// Where the song is, for every instrument.
    pub(crate) fn set_transport(&mut self, transport: gscore_guitar::Transport) {
        for player in self.players.iter_mut().flatten() {
            player.instrument.set_transport(transport);
        }
    }

    /// Ends every note (stop, pause, seek, a new sequence).
    pub(crate) fn silence(&mut self) {
        for player in self.players.iter_mut().flatten() {
            player.end_all();
        }
        self.resync = true;
        self.restrike = false;
        self.sequence = 0;
    }

    /// Starts the notes held at the position again with the next block (playback resumes
    /// after a pause).
    pub(crate) fn restrike(&mut self) {
        self.resync = true;
        self.restrike = true;
    }

    /// Sets up which of `sequence`'s tracks an instrument plays.
    pub(crate) fn follow(&mut self, sequence: &Arc<Sequence>) {
        let address = Arc::as_ptr(sequence) as usize;
        if address == self.sequence {
            return;
        }
        self.sequence = address;
        self.resync = true;
        self.lane_counts = [0; MAX_TRACKS];
        self.live_lane = [usize::MAX; MAX_TRACKS];
        for (position, entry) in sequence.performance.tracks.iter().enumerate() {
            for (index, lane) in entry.lanes.iter().enumerate() {
                if lane.engine != TrackEngine::Plugin
                    || !self.players.get(lane.id).is_some_and(Option::is_some)
                {
                    continue;
                }
                let count = usize::from(self.lane_counts.get(position).copied().unwrap_or(0));
                if let Some(list) = self.lanes_by_track.get_mut(position)
                    && let Some(place) = list.get_mut(count)
                {
                    *place = lane.id;
                    if let Some(total) = self.lane_counts.get_mut(position) {
                        *total = u8::try_from(count.saturating_add(1)).unwrap_or(u8::MAX);
                    }
                }
                if let Some(live) = self.live_lane.get_mut(position)
                    && *live == usize::MAX
                {
                    *live = lane.id;
                    let _ = index;
                }
            }
        }
    }

    /// Starts and ends the notes due at `tick` (when `playing`), then renders `frames`
    /// (at most [`BLOCK`]) of every instrument.
    pub(crate) fn render(
        &mut self,
        sequence: Option<&Arc<Sequence>>,
        tick: u64,
        playing: bool,
        frames: usize,
    ) {
        if let Some(sequence) = sequence
            && playing
            && self.lane_counts.iter().any(|count| *count > 0)
        {
            self.advance(&sequence.performance, tick);
        }
        let frames = frames.min(BLOCK);
        for player in self.players.iter_mut().flatten() {
            player.render(frames);
        }
    }

    fn advance(&mut self, performance: &Performance, tick: u64) {
        if self.resync {
            self.cursor = performance.by_start.partition_point(|&index| {
                performance
                    .notes
                    .get(index)
                    .is_some_and(|note| note.start < tick)
            });
            self.resync = false;
            if std::mem::take(&mut self.restrike) {
                self.start_held(performance, tick);
            }
        }
        for player in self.players.iter_mut().flatten() {
            player.follow_notes(tick);
        }
        while let Some(note) = performance
            .by_start
            .get(self.cursor)
            .and_then(|&index| performance.notes.get(index))
            .copied()
        {
            if note.start > tick {
                break;
            }
            self.cursor = self.cursor.saturating_add(1);
            if note.end <= tick {
                continue;
            }
            self.start(performance, note, tick);
        }
    }

    /// Starts `note` on the instrument of its lane, if one plays it.
    fn start(&mut self, performance: &Performance, note: PlayedNote, tick: u64) {
        let Some(lane) = performance
            .tracks
            .get(note.track)
            .and_then(|track| track.lanes.get(note.lane))
        else {
            return;
        };
        if lane.engine != TrackEngine::Plugin {
            return;
        }
        if let Some(player) = self.players.get_mut(lane.id).and_then(Option::as_deref_mut) {
            player.start(note, tick);
        }
    }

    /// Starts the notes held at `tick` again, except drum hits.
    fn start_held(&mut self, performance: &Performance, tick: u64) {
        for &index in performance.by_start.get(..self.cursor).unwrap_or_default() {
            let Some(note) = performance.notes.get(index) else {
                continue;
            };
            let drums = performance
                .tracks
                .get(note.track)
                .is_some_and(|track| track.sound.percussion);
            if !drums && note.held_at(tick) {
                self.start(performance, note.restruck(), tick);
            }
        }
    }

    /// Starts or ends a note played live (a monitored MIDI input) on the instrument of the
    /// sequence's track `note.track` (its first plugin lane).
    pub(crate) fn live(&mut self, note: gscore_play::LiveNote) {
        let Some(&lane) = self.live_lane.get(note.track) else {
            return;
        };
        let Some(player) = self.players.get_mut(lane).and_then(Option::as_deref_mut) else {
            return;
        };
        let key = note.key.min(127);
        let event = if note.velocity > 0 {
            InstrumentEvent::On {
                velocity: f32::from(note.velocity.min(127)) / 127.0,
            }
        } else {
            InstrumentEvent::Off
        };
        player.instrument.note(
            0,
            InstrumentNote {
                id: LIVE_IDS | u32::from(key),
                key,
                event,
            },
        );
    }

    /// The stereo sound of the instrument playing the lane key `lane`.
    pub(crate) fn output(&self, lane: usize) -> Option<(&[f32], &[f32])> {
        let player = self.players.get(lane)?.as_deref()?;
        let [left, right] = &player.output;
        Some((&left[..], &right[..]))
    }
}
