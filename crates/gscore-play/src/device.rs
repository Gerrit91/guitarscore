//! Messages for the player's own MIDI device (an amp, a modeller, a pedalboard): when the
//! song changes to a sound that has some, and at the points written for them.
//!
//! They belong to no track of a [`Sequence`]: a muted track still switches the device, as the
//! player is the one who plays it.

use std::collections::BTreeMap;

use gscore_model::{MeasureIndex, MidiAction, MidiMessage, Song, TrackIndex};

use crate::event::{Channel, MidiEvent};
use crate::sequence::{MeasureSpan, Sequence, TimedEvent, rank};

/// The [`TimedEvent::track`] of messages for the device.
pub const DEVICE_TRACK: usize = usize::MAX - 1;

/// What each sound sends: the track, its sound and the messages.
pub type SoundMessages = [(usize, usize, Vec<MidiMessage>)];

/// What a device was sent last, in the order it came.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DeviceState(Vec<MidiMessage>);

impl DeviceState {
    /// Notes that `message` was sent.
    pub fn sent(&mut self, message: MidiMessage) {
        self.0.retain(|known| !known.same_target(message));
        self.0.push(message);
    }

    /// Whether `message` was the last of its kind.
    pub fn has(&self, message: MidiMessage) -> bool {
        self.0.contains(&message)
    }

    /// What brings a device from here to `wanted`. After another program everything that
    /// followed it on its channel comes again: a program sets the controllers its own way.
    fn to(&self, wanted: &DeviceState) -> Vec<MidiMessage> {
        let mut changed = [false; 17];
        let wanted = wanted.0.iter().copied();
        wanted
            .filter(|&message| {
                let Some(changed) = changed.get_mut(usize::from(message.channel)) else {
                    return false;
                };
                let send = *changed || !self.has(message);
                *changed |= send && matches!(message.action, MidiAction::Program(_));
                send
            })
            .collect()
    }
}

/// `message` as it is sent, on each of its channels.
pub fn device_event(message: MidiMessage) -> impl Iterator<Item = MidiEvent> {
    message.on_channels().filter_map(|message| {
        let channel = Channel::new(message.channel.checked_sub(1)?)?;
        Some(match message.action {
            MidiAction::Program(program) => MidiEvent::ProgramChange { channel, program },
            MidiAction::Control(controller, value) => MidiEvent::Control {
                channel,
                controller,
                value,
            },
        })
    })
}

/// The message `event` sends, if it is one a device is sent.
pub fn device_message(event: MidiEvent) -> Option<MidiMessage> {
    let action = match event {
        MidiEvent::ProgramChange { program, .. } => MidiAction::Program(program),
        MidiEvent::Control {
            controller, value, ..
        } => MidiAction::Control(controller, value),
        _ => return None,
    };
    let channel = event.channel().get().saturating_add(1);
    Some(MidiMessage::new(channel, action))
}

/// Whether `song` sends anything, its sounds sending `sounds`.
pub fn sends_to_device(song: &Song, sounds: &SoundMessages) -> bool {
    song.has_midi_points() || sounds.iter().any(|(.., messages)| !messages.is_empty())
}

/// What `song`, played in the order of `measures`, sends, in time order.
///
/// A bar that is jumped back to begins with what it began with the first time, as the
/// tracks' sounds do.
pub fn device_events(
    song: &Song,
    measures: &[MeasureSpan],
    sounds: &SoundMessages,
) -> Vec<TimedEvent> {
    let Some(first) = measures.first() else {
        return Vec::new();
    };
    let of_sound = |track: usize, sound: usize| {
        let mut all = sounds.iter();
        let found = all.find(|(of, index, _)| (*of, *index) == (track, sound));
        found.map_or(&[][..], |(.., messages)| messages.as_slice())
    };
    let tracks = || (0..song.track_count()).map(TrackIndex::new);
    let mut state = DeviceState::default();
    let mut sent: Vec<(u64, MidiMessage)> = Vec::new();
    for track in tracks() {
        let sound = song.sound_at(track, first.measure, 0.0);
        for &message in of_sound(track.get(), sound) {
            for message in message.on_channels() {
                state.sent(message);
                sent.push((first.start, message));
            }
        }
    }
    let mut began_with: BTreeMap<MeasureIndex, DeviceState> = BTreeMap::new();
    let mut before = None;
    for span in measures {
        if before.is_some_and(|before| span.measure <= before)
            && let Some(wanted) = began_with.get(&span.measure)
        {
            for message in state.to(wanted) {
                state.sent(message);
                sent.push((span.start, message));
            }
        }
        before = Some(span.measure);
        let _ = began_with
            .entry(span.measure)
            .or_insert_with(|| state.clone());
        let mut here: Vec<(u64, &[MidiMessage])> = Vec::new();
        for track in tracks() {
            for switch in song.sound_switches(track, span.measure) {
                let tick = span.tick_at(switch.position);
                // What the song starts with was sent.
                if tick > first.start {
                    here.push((tick, of_sound(track.get(), switch.sound)));
                }
            }
            for point in song.midi_points(track, span.measure) {
                here.push((span.tick_at(point.position), &point.messages));
            }
        }
        here.sort_by_key(|(tick, _)| *tick);
        for (tick, messages) in here {
            for &message in messages {
                for message in message.on_channels() {
                    state.sent(message);
                    sent.push((tick, message));
                }
            }
        }
    }
    let events = sent.into_iter().flat_map(|(tick, message)| {
        device_event(message).map(move |event| TimedEvent {
            tick,
            track: DEVICE_TRACK,
            event,
        })
    });
    events.collect()
}

impl Sequence {
    /// This sequence with `events` ([`device_events`]) sent along.
    pub fn with_device_events(mut self, events: &[TimedEvent]) -> Self {
        self.events.extend_from_slice(events);
        self.events
            .sort_by_key(|event| (event.tick, rank(&event.event)));
        self
    }

    /// What the device must have been sent before playing from `tick`: the last message of
    /// each kind before it, but for those that come at `tick` itself.
    pub(crate) fn device_setup_at(&self, tick: u64) -> impl Iterator<Item = TimedEvent> + '_ {
        let end = self.events.partition_point(|event| event.tick <= tick);
        let events = self.events.get(..end).unwrap_or_default();
        let device = |event: &TimedEvent| {
            (event.track == DEVICE_TRACK)
                .then(|| device_message(event.event))
                .flatten()
        };
        let due = move |event: &TimedEvent| event.tick < tick || event.tick == 0;
        events
            .iter()
            .enumerate()
            .filter(move |(at, event)| {
                let Some(message) = device(event).filter(|_| due(event)) else {
                    return false;
                };
                let later = events.get(at.saturating_add(1)..).unwrap_or_default();
                let mut later = later.iter().filter_map(device);
                !later.any(|other| other.same_target(message))
            })
            .map(|(_, event)| *event)
    }
}
