//! The MIDI form of a [`Performance`]: a channel per track, borrowed channels for notes
//! whose pitch moves, that stop dead or fade (AGENTS.md section 5, decision 10), and the
//! timed messages that play every note on a General MIDI synthesizer.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, VecDeque};

use gscore_model::{TrackIndex, Wah};

use crate::channels::ChannelAllocator;
use crate::event::{Channel, MidiEvent, controller};
use crate::file_channels;
use crate::performance::{Performance, PerformanceMixChange, PlayedNote, TrackEngine};
use crate::pitch;
use crate::sequence::{SequenceTrack, TimedEvent, rank, sound_events};
use crate::strokes;
use crate::tempo::PPQ;

/// How long a borrowed channel stays reserved after its note ends, for the release that
/// still sounds (and would follow the next note's bend): a quarter note.
pub(crate) const RELEASE_TICKS: u64 = PPQ as u64;
/// A General MIDI guitar has no palm-muted samples: a palm-muted note stands in as a
/// softer note (this share of its velocity, percent) cut dead after an eighth note at most.
const PALM_MUTE_PERCENT: u32 = 85;
const PALM_MUTE_TICKS: u64 = PPQ as u64 / 2;

/// What [`derive`] makes of a performance.
pub(crate) struct Midi {
    /// The tracks with their channels.
    pub(crate) tracks: Vec<SequenceTrack>,
    /// Each track's setup at tick 0, then every note's messages (not yet sorted).
    pub(crate) events: Vec<TimedEvent>,
    /// The channel each note of the performance plays on, in the order of its notes.
    pub(crate) channels: Vec<Channel>,
    /// Notes that play without their pitch movement (no free channel).
    pub(crate) degraded_pitch_bends: usize,
}

/// Which channel everything plays on.
pub(crate) struct Assigned {
    /// Each track's.
    pub(crate) own: Vec<Channel>,
    /// Each note's.
    pub(crate) notes: Vec<Channel>,
    /// Whether the channel is set up for that note: it is borrowed, or bends.
    pub(crate) set_up: Vec<bool>,
    /// Notes that go without their pitch movement.
    pub(crate) lost: usize,
}

/// The MIDI messages of `performance` for playing: the tracks' channels and sounds, then the
/// notes.
pub(crate) fn derive(performance: &Performance) -> Midi {
    let (own, free) = track_channels(performance);
    let notes = midi_notes(performance);
    let base = notes.iter().map(|note| own.get(note.track).copied());
    let base: Vec<Channel> = base.map(|own| own.unwrap_or(Channel::PERCUSSION)).collect();
    let mut channels = base.clone();
    let lost = assign_pitch_channels(&notes, &mut channels, free);
    let set_up = channels
        .iter()
        .zip(&base)
        .map(|(channel, own)| channel != own);
    let assigned = Assigned {
        own,
        set_up: set_up.collect(),
        notes: channels,
        lost,
    };
    let levels = level_events(performance, &assigned.own);
    let signs = wah_events(performance, &assigned.own);
    let kits = drum_sound_events(performance, &assigned.own);
    let mut midi = messages(performance, &notes, assigned);
    midi.events.extend(levels);
    midi.events.extend(signs);
    midi.events.extend(kits);
    midi
}

/// The levels the dynamics give the tracks that modelled strings play. A MIDI file has none.
fn level_events(performance: &Performance, own: &[Channel]) -> Vec<TimedEvent> {
    let mut events = Vec::new();
    for (number, (track, &channel)) in performance.tracks.iter().zip(own).enumerate() {
        if !track.has_levels() {
            continue;
        }
        // One at the start always, for a loop or a restart that comes back to it.
        let mut ticks: Vec<u64> = std::iter::once(0).chain(track.level_ticks()).collect();
        ticks.sort_unstable();
        ticks.dedup();
        events.extend(ticks.into_iter().map(|tick| TimedEvent {
            tick,
            track: number,
            event: level_event(channel, track.level_at(tick)),
        }));
    }
    events
}

/// The message that gives `channel` the level of its dynamics.
pub(crate) fn level_event(channel: Channel, level: u8) -> MidiEvent {
    MidiEvent::Control {
        channel,
        controller: controller::DYNAMICS,
        value: level,
    }
}

/// The wah signs of the tracks that have any. A MIDI file has none.
fn wah_events(performance: &Performance, own: &[Channel]) -> Vec<TimedEvent> {
    let mut events = Vec::new();
    for (number, (track, &channel)) in performance.tracks.iter().zip(own).enumerate() {
        if track.wah_changes.is_empty() {
            continue;
        }
        // One at the start always, for a loop or a restart that comes back to it.
        let later = track.wah_changes.iter().map(|change| change.tick);
        let ticks = std::iter::once(0).chain(later.filter(|&tick| tick > 0));
        events.extend(ticks.map(|tick| TimedEvent {
            tick,
            track: number,
            event: wah_event(channel, track.wah_at(tick)),
        }));
    }
    events
}

/// Which of its sounds each drum track with several plays. A MIDI file has none.
fn drum_sound_events(performance: &Performance, own: &[Channel]) -> Vec<TimedEvent> {
    let mut events = Vec::new();
    for (number, (track, &channel)) in performance.tracks.iter().zip(own).enumerate() {
        if !track.has_drum_sounds() {
            continue;
        }
        // One at the start always, for a loop or a restart that comes back to it.
        let later = track.sound_changes.iter().map(|change| change.tick);
        let ticks = std::iter::once(0).chain(later.filter(|&tick| tick > 0));
        events.extend(ticks.map(|tick| TimedEvent {
            tick,
            track: number,
            event: drum_sound_event(channel, track.drum_sound_at(tick)),
        }));
    }
    events
}

/// The message that says which lane's kit and mix a drum track on `channel` plays.
pub(crate) fn drum_sound_event(channel: Channel, lane: u8) -> MidiEvent {
    MidiEvent::Control {
        channel,
        controller: controller::DRUM_SOUND,
        value: lane,
    }
}

/// The message that gives `channel` the wah sign in force.
pub(crate) fn wah_event(channel: Channel, wah: Option<Wah>) -> MidiEvent {
    MidiEvent::Control {
        channel,
        controller: controller::WAH,
        value: match wah {
            None => 0,
            Some(Wah::Closed) => 1,
            Some(Wah::Open) => 127,
        },
    }
}

/// Whether the wah is open by the value of a [`controller::WAH`] message; `None` before the
/// first sign.
pub fn wah_sign(value: u8) -> Option<bool> {
    (value > 0).then_some(value >= 64)
}

/// The MIDI messages of `performance` for a MIDI file: all drums on channel 10, and bends on
/// any channel that is quiet ([`file_channels`]).
pub(crate) fn derive_for_file(performance: &Performance) -> Midi {
    let notes = midi_notes(performance);
    let assigned = file_channels::assign(performance, &notes);
    let given_back = file_channels::given_back(performance, &notes, &assigned);
    let mut midi = messages(performance, &notes, assigned);
    midi.events.extend(given_back);
    midi.events.sort_by_key(|e| (e.tick, rank(&e.event)));
    midi
}

/// The messages of the tracks and `notes` on their channels.
fn messages(performance: &Performance, notes: &[PlayedNote], assigned: Assigned) -> Midi {
    let mut tracks = Vec::with_capacity(performance.tracks.len());
    let mut events = Vec::new();
    for (number, (track, &channel)) in performance.tracks.iter().zip(&assigned.own).enumerate() {
        for event in sound_events(channel, track.sound) {
            events.push(TimedEvent {
                tick: 0,
                track: number,
                event,
            });
        }
        // A sound change: the new program, volume, pan and sends from its tick on. A note
        // already sounding goes on in the old sound.
        for change in &track.sound_changes {
            for event in sound_events(channel, track.sound_at(change.tick)) {
                events.push(TimedEvent {
                    tick: change.tick,
                    track: number,
                    event,
                });
            }
        }
        for change in &track.mix_changes {
            for event in mix_events(channel, change) {
                events.push(TimedEvent {
                    tick: change.tick,
                    track: number,
                    event,
                });
            }
        }
        tracks.push(SequenceTrack {
            track: track.track,
            name: track.name.clone(),
            channel,
            sound: track.sound,
            engine_only: track
                .lanes
                .iter()
                .all(|lane| lane.engine != TrackEngine::SoundFont),
        });
    }
    emit(notes, &assigned, performance, &mut events);
    Midi {
        tracks,
        events,
        channels: assigned.notes,
        degraded_pitch_bends: assigned.lost,
    }
}

/// The notes as the SoundFont plays them: every note. Those of a modelled or plugin lane are
/// played by that engine too; the synthesizer drops them from its own SoundFont by the lane
/// keys in [`SyncEngine`](crate) (MIDI output and export keep them).
fn midi_notes(performance: &Performance) -> Vec<PlayedNote> {
    let notes = performance.notes.iter().map(|note| {
        let note = soundfont_note(note);
        let track = performance.tracks.get(note.track);
        if track.is_some_and(|track| track.sound.percussion) {
            drum_note(note)
        } else {
            note
        }
    });
    notes.collect()
}

/// Whether two notes of a track move, stop and fade as one, so that they can share a channel:
/// the notes of a chord that slides.
pub(crate) fn moves_alike(one: &PlayedNote, other: &PlayedNote) -> bool {
    let movement = |note: &PlayedNote| {
        let PlayedNote {
            track,
            start,
            end,
            pitch,
            damped,
            fade,
            ..
        } = *note;
        (track, start, end, pitch, damped, fade)
    };
    movement(one) == movement(other)
}

/// The channel of each track of `performance`, and those its bent notes may borrow. A silent
/// track keeps its channel, so the others stay on theirs when it is muted; bent notes
/// borrow it last. Only with more tracks than channels do the silent ones give theirs up.
fn track_channels(performance: &Performance) -> (Vec<Channel>, Vec<Channel>) {
    let playing = |track: TrackIndex| {
        let mut tracks = performance.tracks.iter();
        tracks.position(|entry| entry.track == track)
    };
    let mut allocator = ChannelAllocator::default();
    let mut own = vec![None; performance.tracks.len()];
    let mut silent = Vec::new();
    for &(track, percussion) in &performance.places {
        let channel = allocator.allocate(percussion);
        match playing(track).and_then(|position| own.get_mut(position)) {
            Some(place) => *place = Some(channel),
            None if channel != Channel::PERCUSSION => silent.push(channel),
            None => {}
        }
    }
    let placed: Option<Vec<Channel>> = own.into_iter().collect();
    if let Some(own) = placed
        && !allocator.shared()
    {
        let mut free = allocator.free_channels();
        free.extend(silent);
        return (own, free);
    }
    let mut allocator = ChannelAllocator::default();
    let tracks = performance.tracks.iter();
    let own = tracks
        .map(|track| allocator.allocate(track.sound.percussion))
        .collect();
    (own, allocator.free_channels())
}

/// The messages that give `channel` the volume and pan of `change`.
fn mix_events(channel: Channel, change: &PerformanceMixChange) -> [MidiEvent; 2] {
    [
        (controller::VOLUME, change.volume),
        (controller::PAN, change.pan),
    ]
    .map(|(controller, value)| MidiEvent::Control {
        channel,
        controller,
        value: value.min(127),
    })
}

/// `note` as a SoundFont plays it: a palm mute shortened and softened (the modelled strings
/// damp the string instead and play the performance's note as it is).
fn soundfont_note(note: &PlayedNote) -> PlayedNote {
    let mut note = *note;
    if note.palm_mute && !note.dead {
        note.velocity = crate::effects::scale(note.velocity, PALM_MUTE_PERCENT);
        let length = note.end.saturating_sub(note.start);
        note.end = note.start.saturating_add(length.min(PALM_MUTE_TICKS));
        note.damped = true;
    }
    note
}

/// A drum track's `note` as MIDI plays it: always on the kit's own channel. A borrowed
/// channel is a melodic one (no drums there), and the mixer hears a drum track only on its
/// own channel, so a borrowed hit was lost. Drums need no borrowed channel: they never bend,
/// a drum rings out whatever its note-off, and a fade is left out.
fn drum_note(mut note: PlayedNote) -> PlayedNote {
    note.pitch = None;
    note.damped = false;
    note.fade = None;
    note
}

/// Gives every note with a pitch shape, a damped end or a fade a borrowed channel in
/// `channels`, reusing channels as notes end. Returns how many notes with a pitch shape
/// had to go without one.
fn assign_pitch_channels(
    notes: &[PlayedNote],
    channels: &mut [Channel],
    free: Vec<Channel>,
) -> usize {
    let mut free: VecDeque<Channel> = free.into();
    let mut in_use: BinaryHeap<Reverse<(u64, Channel)>> = BinaryHeap::new();
    let mut order: Vec<usize> = notes
        .iter()
        .enumerate()
        .filter(|(_, note)| note.pitch.is_some() || note.damped || note.fade.is_some())
        .map(|(index, _)| index)
        .collect();
    order.sort_by_key(|&index| {
        notes
            .get(index)
            .map_or((0, 0), |note| (note.start, note.end))
    });

    let mut degraded = 0_usize;
    let mut last: Option<(PlayedNote, Channel)> = None;
    for index in order {
        let Some(note) = notes.get(index) else {
            continue;
        };
        if let Some((before, channel)) = last
            && note.pitch.is_some()
            && moves_alike(&before, note)
        {
            if let Some(slot) = channels.get_mut(index) {
                *slot = channel;
            }
            continue;
        }
        let start = note.start;
        while let Some(&Reverse((end, channel))) = in_use.peek() {
            if end <= start {
                let _ = in_use.pop();
                if !free.iter().any(|&free| free == channel) {
                    free.push_back(channel);
                }
            } else {
                break;
            }
        }
        let Some(channel) = free.pop_front() else {
            // A damped note without a channel only keeps its release; a pitch shape is
            // lost, which is reported.
            if note.pitch.is_some() {
                degraded = degraded.saturating_add(1);
            }
            continue;
        };
        if let Some(slot) = channels.get_mut(index) {
            *slot = channel;
            last = Some((*note, channel));
            // A bent note's release rings on after its end: the channel stays its own
            // until that has faded (a damped note is cut at once).
            let release = if note.damped { 0 } else { RELEASE_TICKS };
            in_use.push(Reverse((
                note.end
                    .max(note.start.saturating_add(1))
                    .saturating_add(release),
                channel,
            )));
        }
    }
    degraded
}

/// The MIDI events of `notes`, each on its channel: a borrowed channel's setup and pitch movement, the note-on and note-off (and the
/// cut of a damped note).
fn emit(
    notes: &[PlayedNote],
    assigned: &Assigned,
    performance: &Performance,
    events: &mut Vec<TimedEvent>,
) {
    // Notes that move alike share a channel: it is set up and moved once.
    let mut done = std::collections::BTreeSet::new();
    let channels = assigned.notes.iter().zip(&assigned.set_up);
    for (note, (&channel, &borrowed)) in notes.iter().zip(channels) {
        let borrowed = borrowed && done.insert((channel, note.start));
        let mut push = |tick: u64, event: MidiEvent| {
            events.push(TimedEvent {
                tick,
                track: note.track,
                event,
            });
        };
        if borrowed && let Some(track) = performance.tracks.get(note.track) {
            for event in sound_events(channel, track.sound_at(note.start)) {
                push(note.start, event);
            }
            // The volume and pan go on changing under the note.
            for change in &track.mix_changes {
                if change.tick > note.start && change.tick < note.end {
                    for event in mix_events(channel, change) {
                        push(change.tick, event);
                    }
                }
            }
            let range = note
                .pitch
                .map_or(pitch::BEND_RANGE_SEMITONES, |shape| shape.range());
            for event in pitch::bend_range_setup(channel, range) {
                push(note.start, event);
            }
        }
        if borrowed && let Some(fade) = note.fade {
            for (tick, event) in strokes::fade_events(fade, note.start, note.end, channel) {
                push(tick, event);
            }
        }
        if borrowed && let Some(shape) = note.pitch {
            for (tick, event) in shape.events(channel, note.start) {
                push(tick, event);
            }
        }
        push(
            note.start,
            MidiEvent::NoteOn {
                channel,
                key: note.key,
                velocity: note.velocity,
            },
        );
        let end = note.end.max(note.start.saturating_add(1));
        push(
            end,
            MidiEvent::NoteOff {
                channel,
                key: note.key,
            },
        );
        if borrowed && note.damped {
            // Cut the release: the note stops at its end.
            push(
                end,
                MidiEvent::Control {
                    channel,
                    controller: controller::EXPRESSION,
                    value: 0,
                },
            );
        }
        // No pitch reset at the note's end: its release still sounds and would be pulled
        // back. The channel is set again when it is next borrowed (see
        // `assign_pitch_channels`, which waits for the release first).
    }
}
