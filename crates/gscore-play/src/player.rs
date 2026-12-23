//! The `Player` trait output backends implement, and the [`Scheduler`] that decides which
//! events are due. The scheduler is pure (the backend passes in the time), so it can be
//! tested without a clock or a device.

use std::sync::Arc;

use crate::event::MidiEvent;
use crate::performance::RESTRIKE_LEAST;
use crate::sequence::{Sequence, TimedEvent};

/// Why playback failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlayError {
    /// The output device could not be used.
    Device(String),
    /// The player is gone (its thread stopped).
    Disconnected,
    /// The caller stopped an offline render (an export the user cancelled).
    Cancelled,
}

impl std::fmt::Display for PlayError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PlayError::Device(e) => write!(f, "playback: {e}"),
            PlayError::Disconnected => f.write_str("the player stopped unexpectedly"),
            PlayError::Cancelled => f.write_str("the render was cancelled"),
        }
    }
}

impl std::error::Error for PlayError {}

/// What a player is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayState {
    /// Not playing; the position is at the start.
    Stopped,
    /// Playing.
    Playing,
    /// Not playing; the position is kept.
    Paused,
}

/// An output that plays sequences (a MIDI port, or the internal synthesizer).
pub trait Player {
    /// Makes `sequence` the one to play, stopped at its start.
    fn load(&mut self, sequence: Arc<Sequence>) -> Result<(), PlayError>;
    /// Starts or resumes playing.
    fn play(&mut self) -> Result<(), PlayError>;
    /// Pauses, keeping the position.
    fn pause(&mut self) -> Result<(), PlayError>;
    /// Stops and goes back to the start.
    fn stop(&mut self) -> Result<(), PlayError>;
    /// Moves to `tick`.
    fn seek(&mut self, tick: u64) -> Result<(), PlayError>;
    /// Plays faster (above 1) or slower (below 1) than written.
    fn set_tempo_scale(&mut self, scale: f32) -> Result<(), PlayError>;
    /// Sends one MIDI message at once, without changing the sequence. Used for live mixer
    /// changes (volume and pan), which must not stop or rebuild playback.
    fn send_event(&mut self, event: MidiEvent) -> Result<(), PlayError>;
    /// Swaps in a rebuilt `sequence` at the current position without stopping or silencing
    /// (see [`Scheduler::replace`]); like [`Player::load`] if nothing is loaded.
    fn replace(&mut self, sequence: Arc<Sequence>) -> Result<(), PlayError>;
    /// Starts or ends a note played live beside the sequence (monitoring a MIDI input).
    /// Outputs without strings of their own play it as a note on its channel.
    fn live_note(&mut self, note: LiveNote) -> Result<(), PlayError> {
        let event = if note.velocity > 0 {
            MidiEvent::NoteOn {
                channel: note.channel,
                key: note.key,
                velocity: note.velocity,
            }
        } else {
            MidiEvent::NoteOff {
                channel: note.channel,
                key: note.key,
            }
        };
        self.send_event(event)
    }
    /// The current position in ticks.
    fn position(&self) -> u64;
    /// The position for the screen: like [`Player::position`], but moving smoothly from
    /// frame to frame where the player only learns its position now and then (an audio
    /// callback per buffer). Never use it for timing decisions.
    fn display_position(&self) -> u64 {
        self.position()
    }
    /// Playing, paused or stopped.
    fn state(&self) -> PlayState;
}

/// A note played live beside the sequence: a MIDI input monitored through a track's own
/// sound. The modelled strings play it on the track's string when the loaded sequence has
/// the track; any other output plays it on `channel`, which the caller set up with the
/// track's sound.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LiveNote {
    /// The track's index in the loaded sequence.
    pub track: usize,
    /// The channel it sounds on when no strings play it.
    pub channel: crate::Channel,
    /// The string (1 is the highest).
    pub string: u8,
    /// The key (MIDI note number).
    pub key: u8,
    /// How hard; 0 ends the note.
    pub velocity: u8,
}

/// Allowed tempo scale.
pub const TEMPO_SCALE_RANGE: (f32, f32) = (0.1, 4.0);

/// Walks through a sequence as time passes: give it the elapsed time, get the due events.
#[derive(Debug, Clone)]
pub struct Scheduler {
    sequence: Arc<Sequence>,
    /// Index of the next event to send.
    next: usize,
    /// Where playback (re)started, in ticks, and that tick's time in microseconds.
    anchor_tick: u64,
    anchor_micros: u64,
    tempo_scale: f32,
    position: u64,
}

impl Scheduler {
    /// A scheduler at the start of `sequence`.
    pub fn new(sequence: Arc<Sequence>) -> Self {
        Scheduler {
            sequence,
            next: 0,
            anchor_tick: 0,
            anchor_micros: 0,
            tempo_scale: 1.0,
            position: 0,
        }
    }

    /// The sequence.
    pub fn sequence(&self) -> &Arc<Sequence> {
        &self.sequence
    }

    /// The current position in ticks.
    pub fn position(&self) -> u64 {
        self.position
    }

    /// Whether the end has been reached.
    pub fn finished(&self) -> bool {
        self.position >= self.sequence.end
    }

    /// Moves to `tick`; `elapsed_micros` is the backend's clock now. Events before `tick`
    /// are skipped, except setup (program, volume, pan), which must still reach the synth:
    /// they are returned so the backend sends them.
    pub fn seek(&mut self, tick: u64, elapsed_micros: u64) -> Vec<TimedEvent> {
        self.jump(tick, elapsed_micros);
        if self.position == 0 {
            // From the start, the setup is sent with the other events anyway.
            return Vec::new();
        }
        self.setup().copied().collect()
    }

    /// Moves to `tick` like [`Scheduler::seek`], without collecting the setup: for callers
    /// that must not allocate (an audio callback). Send [`Scheduler::setup`] afterwards
    /// unless `tick` is 0.
    pub fn jump(&mut self, tick: u64, elapsed_micros: u64) {
        let tick = tick.min(self.sequence.end);
        self.next = self.sequence.events.partition_point(|e| e.tick < tick);
        self.anchor(tick, elapsed_micros);
    }

    /// The setup events (program, volume, pan at tick 0), which must reach the synth before
    /// playing from anywhere but the start.
    pub fn setup(&self) -> impl Iterator<Item = &TimedEvent> {
        self.sequence
            .events
            .iter()
            .take_while(|e| e.tick == 0)
            .filter(|e| !e.event.is_note())
    }

    /// Swaps in `sequence` where this one is, keeping the position, clock and tempo scale:
    /// for a rebuilt sequence whose events differ only in their values (a mixer change), so
    /// nothing is sent twice or skipped. If the number of events differs, the next event is
    /// looked up by tick instead. Returns the sequence it replaced.
    pub fn replace(&mut self, sequence: Arc<Sequence>) -> Arc<Sequence> {
        if sequence.events.len() != self.sequence.events.len() {
            self.next = sequence.events.partition_point(|e| e.tick < self.position);
        }
        std::mem::replace(&mut self.sequence, sequence)
    }

    /// How much faster (above 1) or slower than written it plays.
    pub fn tempo_scale(&self) -> f32 {
        self.tempo_scale
    }

    /// The tempo it plays at now, quarter notes a minute: the written tempo at the
    /// position times the tempo scale.
    pub fn bpm(&self) -> f32 {
        self.sequence.tempo.bpm_at(self.position) as f32 * self.tempo_scale
    }

    /// Changes the tempo scale (clamped to [`TEMPO_SCALE_RANGE`]) from now on.
    pub fn set_tempo_scale(&mut self, scale: f32, elapsed_micros: u64) {
        let scale = if scale.is_finite() {
            scale.clamp(TEMPO_SCALE_RANGE.0, TEMPO_SCALE_RANGE.1)
        } else {
            1.0
        };
        self.anchor(self.position, elapsed_micros);
        self.tempo_scale = scale;
    }

    /// Restarts the clock at the current position (after a pause), `elapsed_micros` being
    /// the backend's clock now.
    pub fn resume(&mut self, elapsed_micros: u64) {
        self.anchor(self.position, elapsed_micros);
    }

    /// Hands `send` the events that make the notes held at the position sound again after a
    /// pause ended them: each channel's pitch bend, then the note-ons. Drum hits are left
    /// out (one struck again would be a hit the song does not have), and so are notes with
    /// less than [`RESTRIKE_LEAST`] left. Allocates nothing: an audio callback calls it.
    pub fn restrike(&self, mut send: impl FnMut(&TimedEvent)) {
        let events = &self.sequence.events;
        let (Some(played), Some(coming)) = (events.get(..self.next), events.get(self.next..))
        else {
            return;
        };
        let mut bent = [false; 16];
        for timed in played.iter().rev() {
            if let MidiEvent::PitchBend { channel, .. } = timed.event
                && let Some(seen) = bent.get_mut(usize::from(channel.get()))
                && !std::mem::replace(seen, true)
            {
                send(timed);
            }
        }
        let drums = self.sequence.drum_channels();
        let until = self.position.saturating_add(RESTRIKE_LEAST);
        // The last event of a key says whether it still sounds.
        let mut decided = [0_u128; 16];
        for timed in played.iter().rev() {
            let (channel, key, on) = match timed.event {
                MidiEvent::NoteOn { channel, key, .. } => (channel, key, true),
                MidiEvent::NoteOff { channel, key } => (channel, key, false),
                _ => continue,
            };
            let index = usize::from(channel.get());
            let bit = 1_u128 << (key & 0x7F);
            let Some(keys) = decided.get_mut(index) else {
                continue;
            };
            if *keys & bit != 0 {
                continue;
            }
            *keys |= bit;
            let drum = drums.get(index).copied().unwrap_or(false);
            let ends = || {
                coming
                    .iter()
                    .take_while(|next| next.tick < until)
                    .any(|next| next.event == MidiEvent::NoteOff { channel, key })
            };
            if on && !drum && !ends() {
                send(timed);
            }
        }
    }

    /// Where the piece is at `elapsed_micros` on the backend's clock, in microseconds of
    /// its tempo map (holds included, the tempo scale applied): the time of a recording the
    /// sequence was synchronized to. Unlike [`Self::position`], it moves during a hold.
    pub fn piece_micros(&self, elapsed_micros: u64) -> u64 {
        let played = elapsed_micros.saturating_sub(self.anchor_micros);
        let piece = (played as f64 * f64::from(self.tempo_scale)) as u64;
        self.sequence
            .tempo
            .micros_at(self.anchor_tick)
            .saturating_add(piece)
    }

    /// The events due at `elapsed_micros` on the backend's clock, in order; the position
    /// moves there.
    pub fn advance(&mut self, elapsed_micros: u64) -> &[TimedEvent] {
        // Scaled time: at scale 2, one real microsecond is two microseconds of the piece.
        let tick = self
            .sequence
            .tempo
            .tick_at(self.piece_micros(elapsed_micros))
            .min(self.sequence.end);
        self.position = self.position.max(tick);
        let first = self.next;
        let events = &self.sequence.events;
        let due = events
            .get(first..)
            .map_or(0, |rest| rest.partition_point(|e| e.tick <= self.position));
        self.next = first.saturating_add(due);
        events.get(first..self.next).unwrap_or_default()
    }

    fn anchor(&mut self, tick: u64, elapsed_micros: u64) {
        self.anchor_tick = tick;
        self.anchor_micros = elapsed_micros;
        self.position = tick;
    }
}

#[cfg(test)]
#[allow(clippy::arithmetic_side_effects)]
mod tests {
    use super::*;
    use crate::event::{Channel, MidiEvent};
    use crate::tempo::{PPQ, TempoMap};

    /// One note per quarter for a 4/4 bar at 120 BPM (a quarter is 500 ms).
    fn quarters() -> Arc<Sequence> {
        let channel = Channel::new(0).unwrap();
        let events = (0..4_u64)
            .map(|i| TimedEvent {
                tick: i * u64::from(PPQ),
                track: 0,
                event: MidiEvent::NoteOn {
                    channel,
                    key: 60,
                    velocity: 90,
                },
            })
            .collect();
        Arc::new(Sequence {
            tracks: Vec::new(),
            events,
            tempo: TempoMap::new(120),
            measures: Vec::new(),
            end: 4 * u64::from(PPQ),
            skipped_notes: 0,
            degraded_pitch_bends: 0,
            performance: Default::default(),
        })
    }

    #[test]
    fn events_come_due_as_time_passes() {
        let mut scheduler = Scheduler::new(quarters());
        assert_eq!(scheduler.advance(0).len(), 1);
        assert_eq!(scheduler.advance(400_000).len(), 0);
        assert_eq!(scheduler.advance(1_000_000).len(), 2);
        assert_eq!(scheduler.advance(10_000_000).len(), 1);
        assert!(scheduler.finished());
    }

    #[test]
    fn setup_is_sent_once_whether_starting_or_seeking() {
        let channel = Channel::new(0).unwrap();
        let mut sequence = (*quarters()).clone();
        sequence.events.insert(
            0,
            TimedEvent {
                tick: 0,
                track: 0,
                event: MidiEvent::ProgramChange {
                    channel,
                    program: 25,
                },
            },
        );
        let sequence = Arc::new(sequence);
        let mut scheduler = Scheduler::new(Arc::clone(&sequence));
        assert!(scheduler.seek(0, 0).is_empty());
        let first = scheduler.advance(0);
        assert_eq!(first.iter().filter(|e| !e.event.is_note()).count(), 1);
        // Seeking into the piece skips tick 0, so the setup comes from `seek`.
        let mut later = Scheduler::new(Arc::clone(&sequence));
        assert_eq!(later.seek(u64::from(PPQ), 0).len(), 1);
        // `jump` moves the same way and leaves the setup to the caller.
        let mut jumped = Scheduler::new(sequence);
        jumped.jump(u64::from(PPQ), 0);
        assert_eq!(jumped.position(), later.position());
        assert_eq!(jumped.setup().count(), 1);
        assert_eq!(jumped.advance(0).len(), later.advance(0).len());
    }

    #[test]
    fn a_replaced_sequence_continues_where_playback_is() {
        let mut scheduler = Scheduler::new(quarters());
        assert_eq!(scheduler.advance(0).len(), 1);
        assert_eq!(scheduler.advance(600_000).len(), 1);
        // The same events with other values (a mixer change): nothing is sent again.
        let mut rebuilt = (*quarters()).clone();
        for event in &mut rebuilt.events {
            if let MidiEvent::NoteOn { velocity, .. } = &mut event.event {
                *velocity = 30;
            }
        }
        let old = scheduler.replace(Arc::new(rebuilt));
        assert_eq!(old.events.len(), 4);
        assert_eq!(scheduler.position(), u64::from(PPQ) * 600 / 500);
        let next = scheduler.advance(1_000_000);
        assert_eq!(next.len(), 1, "the third note, from the new sequence");
        assert!(matches!(
            next[0].event,
            MidiEvent::NoteOn { velocity: 30, .. }
        ));
        // A sequence with other events: the next event is found by tick.
        let mut shorter = (*quarters()).clone();
        shorter.events.remove(0);
        let _ = scheduler.replace(Arc::new(shorter));
        assert!(!scheduler.advance(1_600_000).is_empty(), "playback goes on");
        assert!(scheduler.finished() || scheduler.advance(2_000_000).is_empty());
    }

    #[test]
    fn only_notes_still_held_are_struck_again() {
        let quarter = u64::from(PPQ);
        let (guitar, bent) = (Channel::new(0).unwrap(), Channel::new(1).unwrap());
        let on = |tick, channel, key| TimedEvent {
            tick,
            track: 0,
            event: MidiEvent::NoteOn {
                channel,
                key,
                velocity: 90,
            },
        };
        let off = |tick, channel, key| TimedEvent {
            tick,
            track: 0,
            event: MidiEvent::NoteOff { channel, key },
        };
        let bend = |tick, value| TimedEvent {
            tick,
            track: 0,
            event: MidiEvent::PitchBend {
                channel: bent,
                value,
            },
        };
        let mut sequence = (*quarters()).clone();
        sequence.events = vec![
            on(0, guitar, 60),
            on(0, guitar, 64),
            on(0, guitar, 67),
            on(0, bent, 70),
            on(0, Channel::PERCUSSION, 49),
            bend(0, 8_192),
            bend(quarter / 2, 10_000),
            off(quarter / 2, guitar, 60),
            // Over a moment after the pause.
            off(quarter + 1, guitar, 64),
            off(3 * quarter, guitar, 67),
            off(3 * quarter, bent, 70),
            off(3 * quarter, Channel::PERCUSSION, 49),
        ];
        let mut scheduler = Scheduler::new(Arc::new(sequence));
        let _ = scheduler.advance(500_000);
        let mut again = Vec::new();
        scheduler.restrike(|event| again.push(*event));
        assert_eq!(
            again,
            [
                bend(quarter / 2, 10_000),
                on(0, bent, 70),
                on(0, guitar, 67)
            ],
            "the bend first, then the held notes"
        );
    }

    #[test]
    fn seeking_and_tempo_scale_move_the_clock() {
        let mut scheduler = Scheduler::new(quarters());
        let _ = scheduler.seek(2 * u64::from(PPQ), 5_000_000);
        assert_eq!(scheduler.position(), 2 * u64::from(PPQ));
        // Twice as fast: 250 ms of real time is one quarter.
        scheduler.set_tempo_scale(2.0, 5_000_000);
        assert_eq!(scheduler.advance(5_000_000).len(), 1);
        assert_eq!(scheduler.advance(5_250_000).len(), 1);
        assert!(!scheduler.finished());
        assert!(scheduler.advance(5_500_000).is_empty());
        assert!(scheduler.finished());
        // The piece's clock: the anchor's time plus the scaled time since.
        assert_eq!(scheduler.piece_micros(5_100_000), 1_000_000 + 200_000);
        scheduler.set_tempo_scale(f32::NAN, 0);
        let _ = scheduler.seek(u64::MAX, 0);
        assert!(
            scheduler.finished(),
            "seeking past the end stops at the end"
        );
    }
}
