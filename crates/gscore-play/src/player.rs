//! The `Player` trait output backends implement, and the [`Scheduler`] that decides which
//! events are due. The scheduler is pure (the backend passes in the time), so it can be
//! tested without a clock or a device.

use std::sync::Arc;

use crate::event::{MidiEvent, PITCH_BEND_CENTER};
use crate::performance::{Held, RESTRIKE_LEAST};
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
    /// Plays from `looped`'s first tick again whenever its last is reached (`None`: plays
    /// on), in time. A loaded sequence is not looped until told again.
    fn set_loop(&mut self, looped: Option<(u64, u64)>) -> Result<(), PlayError>;
    /// How many times a loop has started over since the player was made.
    fn loop_passes(&self) -> u64;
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

/// What [`Scheduler::replace`] put another sequence in the place of.
#[derive(Debug)]
pub struct Replaced {
    sequence: Arc<Sequence>,
    /// Its next event to send.
    next: usize,
}

impl Replaced {
    /// The sequence that played before.
    pub fn sequence(&self) -> &Arc<Sequence> {
        &self.sequence
    }

    /// The same, to be freed where that may take its time.
    pub fn into_sequence(self) -> Arc<Sequence> {
        self.sequence
    }
}

/// Hands `see` the last note-on or note-off of every channel's key in `played`, the latest
/// first: a note-on still sounds.
fn last_of_keys(played: &[TimedEvent], mut see: impl FnMut(&TimedEvent)) {
    let mut seen = [0_u128; 16];
    for timed in played.iter().rev() {
        let (MidiEvent::NoteOn { channel, key, .. } | MidiEvent::NoteOff { channel, key }) =
            timed.event
        else {
            continue;
        };
        let bit = 1_u128 << (key & 0x7F);
        if let Some(keys) = seen.get_mut(usize::from(channel.get()))
            && *keys & bit == 0
        {
            *keys |= bit;
            see(timed);
        }
    }
}

/// Hands `send` the events that make the notes `held` at `position` of `sequence` sound
/// there, `next` being its first event to come: what their channels need, then the
/// note-ons. Drum hits are left out (one struck again would be a hit the song does not
/// have), and so are notes with less than [`RESTRIKE_LEAST`] left. Allocates nothing: an
/// audio callback calls it.
pub(crate) fn strike_held(
    sequence: &Sequence,
    next: usize,
    position: u64,
    held: Held,
    mut send: impl FnMut(&TimedEvent),
) {
    let events = &sequence.events;
    let (Some(played), Some(coming)) = (events.get(..next), events.get(next..)) else {
        return;
    };
    // The pitch each channel has reached.
    let mut bent = [false; 16];
    for timed in played.iter().rev() {
        if let MidiEvent::PitchBend { channel, .. } = timed.event
            && let Some(seen) = bent.get_mut(usize::from(channel.get()))
            && !std::mem::replace(seen, true)
        {
            send(timed);
        }
    }
    let drums = sequence.drum_channels();
    let until = position.saturating_add(RESTRIKE_LEAST);
    let mut set_up = [false; 16];
    last_of_keys(played, |timed| {
        let MidiEvent::NoteOn { channel, key, .. } = timed.event else {
            return;
        };
        let place = usize::from(channel.get());
        let ends = || {
            coming
                .iter()
                .take_while(|next| next.tick < until)
                .any(|next| next.event == MidiEvent::NoteOff { channel, key })
        };
        if drums.get(place).copied().unwrap_or(false)
            || timed.tick < held.since && !is_written(sequence, timed, key, position)
            || ends()
        {
            return;
        }
        // A moving note borrows a channel and sets it up where it starts, which playback
        // that begins here never came past: its sound, its bend range, its level.
        if timed.tick < held.since
            && let Some(done) = set_up.get_mut(place)
            && !std::mem::replace(done, true)
        {
            let from = played.partition_point(|event| event.tick < timed.tick);
            for event in played.get(from..).unwrap_or_default() {
                let own = event.event.channel() == channel;
                let bend = matches!(event.event, MidiEvent::PitchBend { .. });
                if own && !bend && !event.event.is_note() {
                    send(event);
                }
            }
        }
        send(timed);
    });
}

/// Whether the note that `on` starts is written over `position`.
fn is_written(sequence: &Sequence, on: &TimedEvent, key: u8, position: u64) -> bool {
    let performance = &sequence.performance;
    let start = |&index: &usize| performance.notes.get(index).map_or(0, |note| note.start);
    let first = performance
        .by_start
        .partition_point(|index| start(index) < on.tick);
    let together = performance.by_start.get(first..).unwrap_or_default();
    together
        .iter()
        .take_while(|index| start(index) == on.tick)
        .filter_map(|&index| performance.notes.get(index))
        .filter(|note| (note.track, note.key) == (on.track, key))
        .any(|note| note.struck_at(position, Held::WRITTEN))
}

/// Walks through a sequence as time passes: give it the elapsed time, get the due events.
#[derive(Debug, Clone)]
pub struct Scheduler {
    sequence: Arc<Sequence>,
    /// Index of the next event to send.
    next: usize,
    /// Where playback (re)started, in microseconds of the piece (its tempo map, holds
    /// included), and when that was on the backend's clock.
    anchor_piece: u64,
    anchor_micros: u64,
    tempo_scale: f32,
    /// Where it is: in ticks, and in microseconds of the piece (which go on in a hold).
    position: u64,
    piece: u64,
}

impl Scheduler {
    /// A scheduler at the start of `sequence`.
    pub fn new(sequence: Arc<Sequence>) -> Self {
        Scheduler {
            sequence,
            next: 0,
            anchor_piece: 0,
            anchor_micros: 0,
            tempo_scale: 1.0,
            position: 0,
            piece: 0,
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
        self.setup().collect()
    }

    /// Moves to `tick` like [`Scheduler::seek`], without collecting the setup: for callers
    /// that must not allocate (an audio callback). Send [`Scheduler::setup`] afterwards
    /// unless `tick` is 0.
    pub fn jump(&mut self, tick: u64, elapsed_micros: u64) {
        let tick = tick.min(self.sequence.end);
        self.next = self.sequence.events.partition_point(|e| e.tick < tick);
        self.position = tick;
        self.piece = self.sequence.tempo.micros_at(tick);
        self.resume(elapsed_micros);
    }

    /// The setup (program, volume, pan) in force here, which must reach the synth before
    /// playing from anywhere but the start.
    pub fn setup(&self) -> impl Iterator<Item = TimedEvent> + '_ {
        self.sequence.setup_at(self.position)
    }

    /// Swaps in `sequence` where this one is, keeping the position and tempo scale: for a
    /// rebuilt sequence (a mixer change, the metronome, a recording's sync points), so
    /// nothing is sent twice or skipped. Give what it returns to [`Scheduler::settle`] if
    /// tracks may have been muted or unmuted.
    pub fn replace(&mut self, sequence: Arc<Sequence>, elapsed_micros: u64) -> Replaced {
        let next = self.next;
        // The events at the position itself were sent, unless playback was just moved here.
        let sent = self.next.checked_sub(1).and_then(|last| {
            let last = self.sequence.events.get(last)?;
            Some(last.tick >= self.position)
        });
        let position = self.position;
        self.next = sequence.events.partition_point(|event| {
            event.tick < position || (event.tick == position && sent == Some(true))
        });
        let old = std::mem::replace(&mut self.sequence, sequence);
        if old.tempo != self.sequence.tempo {
            // The same place comes at another time.
            self.piece = self.sequence.tempo.micros_at(position);
            self.resume(elapsed_micros);
        }
        Replaced {
            sequence: old,
            next,
        }
    }

    /// Hands `send` what the change from `replaced` to the sequence now playing asks for at
    /// once: the end of every sounding note the new one does not end itself (its track was
    /// muted, or plays on another channel now), then the sound of every track that was not
    /// heard on its channel before. All other notes ring on. Allocates nothing: an audio
    /// callback calls it.
    pub fn settle(&self, replaced: &Replaced, mut send: impl FnMut(MidiEvent)) {
        let (old, new) = (&replaced.sequence, &self.sequence);
        let events = &old.events;
        let (Some(played), Some(coming)) =
            (events.get(..replaced.next), events.get(replaced.next..))
        else {
            return;
        };
        let song_track = |sequence: &Sequence, event: &TimedEvent| {
            let track = sequence.tracks.get(event.track);
            track.map(|track| track.track)
        };
        last_of_keys(played, |started| {
            let MidiEvent::NoteOn { channel, key, .. } = started.event else {
                return;
            };
            let off = MidiEvent::NoteOff { channel, key };
            let end = coming.iter().find(|event| event.event == off);
            let lost = end.is_some_and(|end| {
                let from = new.events.partition_point(|event| event.tick < end.tick);
                let at_end = new.events.get(from..).unwrap_or_default().iter();
                !at_end
                    .take_while(|event| event.tick == end.tick)
                    .any(|event| {
                        event.event == off && song_track(new, event) == song_track(old, started)
                    })
            });
            if lost {
                send(off);
            }
        });
        for event in self.setup() {
            let Some(track) = new.tracks.get(event.track) else {
                continue;
            };
            if event.event.channel() == track.channel
                && old.channel_of(track.track) != Some(track.channel)
            {
                // A bent note may have borrowed the channel.
                if matches!(event.event, MidiEvent::ProgramChange { .. }) {
                    send(MidiEvent::PitchBend {
                        channel: track.channel,
                        value: PITCH_BEND_CENTER,
                    });
                }
                send(event.event);
            }
        }
        // The level of the dynamics here: the mixer starts a rebuilt sequence without one,
        // and the dynamic in force may be the edit.
        for (track, performed) in new.tracks.iter().zip(&new.performance.tracks) {
            if performed.has_levels() {
                let level = performed.level_at(self.position);
                send(crate::midi::level_event(track.channel, level));
            }
            // The wah sign too, for the same reasons.
            if !performed.wah_changes.is_empty() {
                let wah = performed.wah_at(self.position);
                send(crate::midi::wah_event(track.channel, wah));
            }
            // And which kit and mix a drum track plays.
            if performed.has_drum_sounds() {
                let lane = performed.drum_sound_at(self.position);
                send(crate::midi::drum_sound_event(track.channel, lane));
            }
        }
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
        self.resume(elapsed_micros);
        self.tempo_scale = scale;
    }

    /// Restarts the clock where the piece is (after a pause), `elapsed_micros` being the
    /// backend's clock now.
    pub fn resume(&mut self, elapsed_micros: u64) {
        self.anchor_piece = self.piece;
        self.anchor_micros = elapsed_micros;
    }

    /// Hands `send` the events that strike the notes `held` at the position, as
    /// [`strike_held`] does.
    pub fn restrike(&self, held: Held, send: impl FnMut(&TimedEvent)) {
        strike_held(&self.sequence, self.next, self.position, held, send);
    }

    /// Where the piece is at `elapsed_micros` on the backend's clock, in microseconds of
    /// its tempo map (holds included, the tempo scale applied): the time of a recording the
    /// sequence was synchronized to. Unlike [`Self::position`], it moves during a hold.
    pub fn piece_micros(&self, elapsed_micros: u64) -> u64 {
        let played = elapsed_micros.saturating_sub(self.anchor_micros);
        let piece = (played as f64 * f64::from(self.tempo_scale)) as u64;
        self.anchor_piece.saturating_add(piece)
    }

    /// When playback comes to `tick` on the backend's clock (rounded up, so that
    /// [`Scheduler::advance`] then finds its events due).
    pub fn due_at(&self, tick: u64) -> u64 {
        let piece = self.sequence.tempo.micros_at(tick);
        let left = piece.saturating_sub(self.anchor_piece);
        let left = (left as f64 / f64::from(self.tempo_scale)).ceil() as u64;
        self.anchor_micros.saturating_add(left)
    }

    /// The ticks of the notes still to come up to `last`, in order (one for each note).
    pub fn notes_until(&self, last: u64) -> impl Iterator<Item = u64> + '_ {
        let rest = self.sequence.events.get(self.next..).unwrap_or_default();
        rest.iter()
            .take_while(move |event| event.tick <= last)
            .filter(|event| matches!(event.event, MidiEvent::NoteOn { .. }))
            .map(|event| event.tick)
    }

    /// When playback came to `tick` on the backend's clock, which is now at
    /// `elapsed_micros`; `None` if it has not yet.
    pub fn reached(&self, tick: u64, elapsed_micros: u64) -> Option<u64> {
        let piece = self.piece_micros(elapsed_micros);
        let tempo = &self.sequence.tempo;
        match piece.checked_sub(tempo.micros_at(tick)) {
            Some(over) => {
                let over = (over as f64 / f64::from(self.tempo_scale)) as u64;
                Some(elapsed_micros.saturating_sub(over))
            }
            // Rounding: the position would be there.
            None => (tempo.tick_at(piece) >= tick).then_some(elapsed_micros),
        }
    }

    /// The events still to come before `tick`, where playback is about to leave (a loop).
    pub fn rest_before(&self, tick: u64) -> &[TimedEvent] {
        let rest = self.sequence.events.get(self.next..).unwrap_or_default();
        let due = rest.partition_point(|event| event.tick < tick);
        rest.get(..due).unwrap_or_default()
    }

    /// The events due at `elapsed_micros` on the backend's clock, in order; the position
    /// moves there.
    pub fn advance(&mut self, elapsed_micros: u64) -> &[TimedEvent] {
        // Scaled time: at scale 2, one real microsecond is two microseconds of the piece.
        self.piece = self.piece_micros(elapsed_micros);
        let tick = self
            .sequence
            .tempo
            .tick_at(self.piece)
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
        let old = scheduler.replace(Arc::new(rebuilt), 0);
        assert_eq!(old.sequence().events.len(), 4);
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
        let _ = scheduler.replace(Arc::new(shorter), 0);
        assert!(!scheduler.advance(1_600_000).is_empty(), "playback goes on");
        assert!(scheduler.finished() || scheduler.advance(2_000_000).is_empty());
    }

    #[test]
    fn a_new_tempo_goes_on_where_playback_is() {
        let quarter = u64::from(PPQ);
        for bpm in [60, 240] {
            let mut scheduler = Scheduler::new(quarters());
            // Exactly on the third note, which is sent.
            assert_eq!(scheduler.advance(1_000_000).len(), 3);
            let mut changed = (*quarters()).clone();
            changed.tempo = TempoMap::new(bpm);
            let _ = scheduler.replace(Arc::new(changed), 1_000_000);
            assert!(scheduler.advance(1_000_000).is_empty(), "sent before");
            assert_eq!(scheduler.position(), 2 * quarter);
            let one = 60_000_000 / u64::from(bpm);
            assert!(scheduler.advance(1_000_000 + one / 2).is_empty());
            assert_eq!(scheduler.position(), 2 * quarter + quarter / 2);
            assert_eq!(scheduler.advance(1_000_000 + one).len(), 1);
        }
    }

    #[test]
    fn a_hold_goes_on_through_a_pause_and_a_new_speed() {
        let quarter = u64::from(PPQ);
        let mut held = (*quarters()).clone();
        // A second's hold before the second note, which comes after 1.5 s.
        held.tempo.pause(quarter, 1_000_000);
        let mut scheduler = Scheduler::new(Arc::new(held));
        assert_eq!(scheduler.advance(1_000_000).len(), 1);
        scheduler.set_tempo_scale(0.5, 1_000_000);
        // Half of the hold is left, and takes twice as long.
        assert!(scheduler.advance(1_900_000).is_empty());
        // Paused for eight seconds.
        scheduler.resume(9_900_000);
        assert!(scheduler.advance(9_990_000).is_empty());
        assert_eq!(scheduler.advance(10_010_000).len(), 1);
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
        scheduler.restrike(Held { since: 0 }, |event| again.push(*event));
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
