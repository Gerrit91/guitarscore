//! Which channel each note has in a MIDI file. A file is not mixed by channel, as playback
//! is, so a note that bends may use any channel while its owner is quiet, its own track's
//! too: with many tracks few channels are left over, and bends were lost.

use crate::channels::MELODIC;
use crate::event::{Channel, MidiEvent};
use crate::midi::{Assigned, RELEASE_TICKS, moves_alike};
use crate::performance::{Performance, PlayedNote};
use crate::pitch;
use crate::sequence::{TimedEvent, sound_events};

/// A time a channel is in use.
#[derive(Debug, Clone, Copy)]
struct Use {
    start: u64,
    end: u64,
    /// When it has faded, too.
    quiet: u64,
    /// The track that plays; `None` for several.
    track: Option<usize>,
}

impl Use {
    fn of(note: &PlayedNote) -> Use {
        let end = note.end.max(note.start.saturating_add(1));
        let release = if note.damped { 0 } else { RELEASE_TICKS };
        Use {
            start: note.start,
            end,
            quiet: end.saturating_add(release),
            track: Some(note.track),
        }
    }

    /// Whether `next` can follow on the same channel. The messages of two tracks at one tick
    /// have no order in a file, so another track waits until this one is quiet; so does its
    /// own track if it is to be `clean`, or what still rings is bent as well.
    fn lets(&self, next: &Use, clean: bool) -> bool {
        if self.track.is_some() && self.track == next.track && !clean {
            self.end <= next.start
        } else {
            self.quiet < next.start
        }
    }
}

/// A channel of the file.
struct Line {
    channel: Channel,
    /// In order, none overlapping another.
    uses: Vec<Use>,
    /// The tracks whose channel it is.
    owners: Vec<usize>,
    /// Where an owner changes its sound, volume or pan.
    changes: Vec<u64>,
}

impl Line {
    /// Where `wanted` goes among the uses, if there is room for it.
    fn room(&self, wanted: &Use, clean: bool) -> Option<usize> {
        let at = self.uses.partition_point(|own| own.start <= wanted.start);
        let before = at.checked_sub(1).and_then(|before| self.uses.get(before));
        let free = before.is_none_or(|before| before.lets(wanted, clean))
            && self
                .uses
                .get(at)
                .is_none_or(|after| wanted.lets(after, clean));
        let own = wanted
            .track
            .is_some_and(|track| self.owners.contains(&track));
        let changed = |tick: &u64| (wanted.start..=wanted.quiet).contains(tick);
        (free && (own || !self.changes.iter().any(changed))).then_some(at)
    }
}

/// The channels of a file for `notes`, the notes of `performance` as MIDI plays them.
pub(crate) fn assign(performance: &Performance, notes: &[PlayedNote]) -> Assigned {
    let own = own_channels(performance);
    let mut lines = lines(performance, notes, &own);
    let of_track = |track: usize| own.get(track).copied().unwrap_or(Channel::PERCUSSION);
    let mut assigned = Assigned {
        notes: notes.iter().map(|note| of_track(note.track)).collect(),
        set_up: vec![false; notes.len()],
        own: own.clone(),
        lost: 0,
    };
    let mut order: Vec<usize> = (0..notes.len()).collect();
    order.sort_by_key(|&index| notes.get(index).map(|note| (note.start, note.end)));
    // Bends first: a note that only stops dead or fades can do without.
    for bends in [true, false] {
        let mut last: Option<(usize, bool)> = None;
        for &index in &order {
            let Some(note) = notes.get(index) else {
                continue;
            };
            let other = note.damped || note.fade.is_some();
            if note.pitch.is_some() != bends || !(bends || other) {
                continue;
            }
            // A chord that slides moves as one.
            let alike = last.filter(|(before, _)| {
                let before = notes.get(*before);
                before.is_some_and(|before| moves_alike(before, note))
            });
            let found = match alike {
                Some((before, true)) => assigned.notes.get(before).copied(),
                Some((_, false)) => None,
                None => place(&mut lines, &Use::of(note), of_track(note.track), bends),
            };
            last = Some((index, found.is_some()));
            if let Some(channel) = found {
                if let Some(slot) = assigned.notes.get_mut(index) {
                    *slot = channel;
                }
                if let Some(slot) = assigned.set_up.get_mut(index) {
                    *slot = true;
                }
            } else if bends {
                assigned.lost = assigned.lost.saturating_add(1);
            }
        }
    }
    assigned
}

/// Each track's channel: all drums on 10, as General MIDI has them, every other track its
/// own while there are enough.
fn own_channels(performance: &Performance) -> Vec<Channel> {
    let mut melodic = MELODIC.iter().copied().cycle().filter_map(Channel::new);
    let tracks = performance.tracks.iter();
    tracks
        .map(|track| {
            let next = if track.sound.percussion {
                None
            } else {
                melodic.next()
            };
            next.unwrap_or(Channel::PERCUSSION)
        })
        .collect()
}

/// The channels with what plays on them for sure: the notes that do not bend. Those no
/// track has come first.
fn lines(performance: &Performance, notes: &[PlayedNote], own: &[Channel]) -> Vec<Line> {
    let channels = MELODIC.iter().copied().filter_map(Channel::new);
    let mut lines: Vec<Line> = channels
        .map(|channel| {
            let tracks = own.iter().enumerate();
            let owners: Vec<usize> = tracks
                .filter(|(_, own)| **own == channel)
                .map(|(track, _)| track)
                .collect();
            let tracks = owners.iter().filter_map(|at| performance.tracks.get(*at));
            let changes = tracks.flat_map(|track| {
                let sounds = track.sound_changes.iter().map(|change| change.tick);
                sounds.chain(track.mix_changes.iter().map(|change| change.tick))
            });
            Line {
                channel,
                changes: changes.collect(),
                uses: together(
                    notes
                        .iter()
                        .filter(|note| note.pitch.is_none() && owners.contains(&note.track)),
                ),
                owners,
            }
        })
        .collect();
    lines.sort_by_key(|line| !line.owners.is_empty());
    lines
}

/// When `notes` sound, those that overlap joined.
fn together<'a>(notes: impl Iterator<Item = &'a PlayedNote>) -> Vec<Use> {
    let mut each: Vec<Use> = notes.map(Use::of).collect();
    each.sort_by_key(|one| one.start);
    let mut uses: Vec<Use> = Vec::new();
    for one in each {
        match uses.last_mut() {
            Some(last) if one.start < last.end => {
                last.end = last.end.max(one.end);
                last.quiet = last.quiet.max(one.quiet);
                last.track = last.track.filter(|track| Some(*track) == one.track);
            }
            _ => uses.push(one),
        }
    }
    uses
}

/// Finds a channel for `wanted` and marks it used: one no track has, its track's own, or for
/// a `bend` that of another track; first where nothing rings that would be bent with it.
fn place(lines: &mut [Line], wanted: &Use, own: Channel, bend: bool) -> Option<Channel> {
    let turn = |line: &Line| match line.owners.is_empty() {
        true => 0,
        false if line.channel == own => 1,
        false => 2,
    };
    for clean in [true, false] {
        let open = lines
            .iter_mut()
            .filter(|line| bend || line.owners.is_empty());
        let open = open.filter_map(|line| Some((line.room(wanted, clean)?, line)));
        if let Some((at, line)) = open.min_by_key(|(_, line)| turn(line)) {
            line.uses.insert(at, *wanted);
            return Some(line.channel);
        }
    }
    None
}

/// The messages that give a channel back: its owner's sound and no bend, where the owner
/// plays on after another note had the channel (or, with more tracks than channels, after
/// another owner).
pub(crate) fn given_back(
    performance: &Performance,
    notes: &[PlayedNote],
    assigned: &Assigned,
) -> Vec<TimedEvent> {
    let mut events = Vec::new();
    let mut order: Vec<_> = notes
        .iter()
        .zip(&assigned.notes)
        .zip(&assigned.set_up)
        .collect();
    order.sort_by_key(|((note, _), _)| note.start);
    for channel in MELODIC.iter().copied().filter_map(Channel::new) {
        let owners = assigned.own.iter().enumerate();
        let mut owners = owners.filter(|(_, own)| **own == channel);
        // The track the channel is set up for.
        let mut ready = owners.next_back().map(|(track, _)| track);
        let on_channel = order.iter().filter(|((_, own), _)| **own == channel);
        for &((note, _), &set_up) in on_channel {
            if set_up {
                ready = None;
                continue;
            }
            if ready == Some(note.track) {
                continue;
            }
            ready = Some(note.track);
            let Some(track) = performance.tracks.get(note.track) else {
                continue;
            };
            let sound = sound_events(channel, track.sound_at(note.start));
            let bend = pitch::bend_range_setup(channel, pitch::BEND_RANGE_SEMITONES);
            events.extend(
                sound
                    .into_iter()
                    .chain(bend)
                    .map(|event: MidiEvent| TimedEvent {
                        tick: note.start,
                        track: note.track,
                        event,
                    }),
            );
        }
    }
    events
}
