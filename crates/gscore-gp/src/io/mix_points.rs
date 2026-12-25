//! GuitarScore addition: volume and pan changes within a song. GP3-5 keep them in the mix
//! table of a beat (a new value, reached at once or over some beats), Guitar Pro 7 as
//! automations of the track's channel strip. The model has them as [`MixPoint`]s on the
//! bars; here the mix tables become points when a song is read, and points mix tables when
//! it is written.

use fraction::ToPrimitive;

use crate::io::beat_places::{measure_ticks, nearest_beat, placed_beats, placed_beats_mut};
use crate::io::midi::{from_steps, to_steps};
use crate::io::primitive::round_f64_to_i8;
use crate::model::{
    Beat, DURATION_QUARTER_TIME, MixPoint, MixTableChange, MixTableItem, MixTarget, Song, Track,
};

/// Every track's points, bar by bar.
type Points = Vec<Vec<Vec<MixPoint>>>;

/// A change as a mix table has it, at its place in the written song.
pub(crate) struct Change {
    pub(crate) tick: i64,
    pub(crate) value: f32,
    /// How long it takes to get there, in ticks.
    pub(crate) length: i64,
}

impl Change {
    /// The change to `value` at `tick` that a mix table gives `duration` quarter notes.
    pub(crate) fn new(tick: i64, value: f32, duration: u8) -> Self {
        Change {
            tick,
            value,
            length: i64::from(duration).saturating_mul(DURATION_QUARTER_TIME),
        }
    }
}

/// A point at a place in the written song.
#[derive(Clone, Copy)]
pub(crate) struct Place {
    pub(crate) tick: i64,
    pub(crate) value: f32,
    pub(crate) gradual: bool,
}

const TARGETS: [MixTarget; 2] = [MixTarget::Volume, MixTarget::Pan];

fn item(change: &MixTableChange, target: MixTarget) -> Option<&MixTableItem> {
    match target {
        MixTarget::Volume => change.volume.as_ref(),
        MixTarget::Pan => change.balance.as_ref(),
    }
}

fn item_mut(change: &mut MixTableChange, target: MixTarget) -> &mut Option<MixTableItem> {
    match target {
        MixTarget::Volume => &mut change.volume,
        MixTarget::Pan => &mut change.balance,
    }
}

/// A mix table's step as a share of the most a mixer value can be.
fn share_of_steps(steps: u16) -> f32 {
    f32::from(from_steps(i8::try_from(steps).unwrap_or(i8::MAX))) / 127.0
}

fn midi_of_share(share: f32) -> i8 {
    round_f64_to_i8(f64::from(share.clamp(0.0, 1.0)) * 127.0)
}

/// Where each bar of `track` starts in the written song, and how long it is.
pub(crate) fn bars(track: &Track) -> Vec<(i64, i64)> {
    let mut start = 0_i64;
    track
        .measures
        .iter()
        .map(|measure| {
            let length = measure_ticks(measure);
            let bar = (start, length);
            start = start.saturating_add(length);
            bar
        })
        .collect()
}

/// The value the points in `places` give at `tick`, `start` before the first.
pub(crate) fn value_at(places: &[Place], start: f32, tick: i64) -> f32 {
    let after = places.partition_point(|place| place.tick <= tick);
    let Some(from) = after.checked_sub(1).and_then(|last| places.get(last)) else {
        return start;
    };
    match places.get(after) {
        Some(to) if from.gradual => {
            let share = tick.saturating_sub(from.tick) as f32
                / to.tick.saturating_sub(from.tick).max(1) as f32;
            from.value + (to.value - from.value) * share
        }
        _ => from.value,
    }
}

/// The points the mix table changes of one value make: a gradual change starts from the
/// value in force, and one that comes before it has ended cuts it off there.
pub(crate) fn places_of(changes: &[&Change], start: f32, end: i64) -> Vec<Place> {
    let mut places: Vec<Place> = Vec::new();
    for change in changes {
        let current = value_at(&places, start, change.tick);
        let cut = places.last().is_some_and(|last| last.tick > change.tick);
        // The end of a gradual change stays when this one starts right there.
        let ends_here = places.len().checked_sub(2).and_then(|at| places.get(at));
        let ends_here = ends_here.is_some_and(|before| before.gradual);
        places.retain(|place| {
            place.tick < change.tick || (ends_here && place.tick == change.tick && !place.gradual)
        });
        let here = |value, gradual| Place {
            tick: change.tick,
            value,
            gradual,
        };
        let reached = change.tick.saturating_add(change.length);
        if change.length > 0 && change.tick < end {
            places.push(here(current, true));
            // Past the song's end it only gets part of the way.
            let last = reached.min(end);
            let share = last.saturating_sub(change.tick) as f32 / change.length as f32;
            places.push(Place {
                tick: last,
                value: current + (change.value - current) * share,
                gradual: false,
            });
        } else {
            if cut {
                places.push(here(current, false));
            }
            places.push(here(change.value, false));
        }
    }
    places
}

/// Puts `places` on their bars.
fn spread(places: &[Place], target: MixTarget, bars: &[(i64, i64)], points: &mut [Vec<MixPoint>]) {
    for place in places {
        let bar = bars
            .partition_point(|&(start, _)| start <= place.tick)
            .saturating_sub(1);
        let (Some(&(start, length)), Some(points)) = (bars.get(bar), points.get_mut(bar)) else {
            continue;
        };
        points.push(MixPoint {
            position: place.tick.saturating_sub(start) as f32 / length.max(1) as f32,
            target,
            value: place.value,
            gradual: place.gradual,
        });
    }
}

/// Every beat of `track` with a mix table, with its bar and its place in the written song.
pub(crate) fn tables(track: &mut Track) -> impl Iterator<Item = (i64, &mut Beat)> {
    let bars = bars(track);
    track
        .measures
        .iter_mut()
        .zip(bars)
        .flat_map(|(measure, (start, length))| {
            measure
                .voices
                .iter_mut()
                .flat_map(placed_beats_mut)
                .filter(|(_, beat)| beat.effect.mix_table_change.is_some())
                .map(move |(tick, beat)| (start.saturating_add(tick.min(length)), beat))
        })
}

impl Song {
    /// Reads the volume and pan changes in the beats' mix tables into points.
    pub(crate) fn import_mix_points(&mut self) {
        self.start_with_first_changes();
        for (track, bars) in self.tracks_points().into_iter().enumerate() {
            if let Some(track) = self.tracks.get_mut(track) {
                for (measure, points) in track.measures.iter_mut().zip(bars) {
                    measure.mix_points = points;
                }
            }
        }
    }

    /// A change on the song's very first beat is what the track starts with, so it becomes
    /// the mixer's value: a point there would undo what the user sets in the mixer.
    fn start_with_first_changes(&mut self) {
        let mut found: Vec<(Option<usize>, MixTarget, i8)> = Vec::new();
        for (index, track) in self.tracks.iter_mut().enumerate() {
            for (_, beat) in tables(track).filter(|&(tick, _)| tick == 0) {
                let Some(change) = &mut beat.effect.mix_table_change else {
                    continue;
                };
                for target in TARGETS {
                    let item = item_mut(change, target);
                    if let Some(first) = item.take_if(|item| item.duration == 0) {
                        let owner = (!first.all_tracks).then_some(index);
                        let steps = i8::try_from(first.value).unwrap_or(i8::MAX);
                        found.push((owner, target, from_steps(steps)));
                    }
                }
                drop_empty(beat);
            }
        }
        for (owner, target, value) in found {
            let tracks = self.tracks.iter().enumerate();
            let channels: Vec<usize> = tracks
                .filter(|(index, _)| owner.is_none_or(|owner| owner == *index))
                .map(|(_, track)| track.channel_index)
                .collect();
            for channel in channels {
                if let Some(channel) = self.channels.get_mut(channel) {
                    match target {
                        MixTarget::Volume => channel.volume = value,
                        MixTarget::Pan => channel.balance = value,
                    }
                }
            }
        }
    }

    /// The mixer's value `target` of `track`, as a share: what the song starts with.
    fn starting_value(&self, track: &Track, target: MixTarget) -> f32 {
        let channel = self.channels.get(track.channel_index);
        let value = channel.map_or(64, |channel| match target {
            MixTarget::Volume => channel.volume,
            MixTarget::Pan => channel.balance,
        });
        f32::from(value.max(0)) / 127.0
    }

    /// The points the beats' mix tables make.
    fn tracks_points(&self) -> Points {
        let count = self.tracks.len();
        let mut changes: Vec<Vec<(MixTarget, Change)>> = (0..count).map(|_| Vec::new()).collect();
        for (index, track) in self.tracks.iter().enumerate() {
            for (measure, (start, length)) in track.measures.iter().zip(bars(track)) {
                for (offset, beat) in measure.voices.iter().flat_map(placed_beats) {
                    let Some(table) = &beat.effect.mix_table_change else {
                        continue;
                    };
                    for target in TARGETS {
                        let Some(item) = item(table, target) else {
                            continue;
                        };
                        let own = index..index.saturating_add(1);
                        let tracks = if item.all_tracks { 0..count } else { own };
                        for changes in changes.get_mut(tracks).unwrap_or_default() {
                            let tick = start.saturating_add(offset.min(length));
                            let value = share_of_steps(item.value);
                            changes.push((target, Change::new(tick, value, item.duration)));
                        }
                    }
                }
            }
        }
        self.tracks
            .iter()
            .zip(&mut changes)
            .map(|(track, changes)| {
                changes.sort_by_key(|(_, change)| change.tick);
                let bars = bars(track);
                let end = bars
                    .last()
                    .map_or(0, |&(start, length)| start.saturating_add(length));
                let mut points = vec![Vec::new(); bars.len()];
                for target in TARGETS {
                    let changes: Vec<&Change> = changes
                        .iter()
                        .filter(|(own, _)| *own == target)
                        .map(|(_, change)| change)
                        .collect();
                    let places = places_of(&changes, self.starting_value(track, target), end);
                    spread(&places, target, &bars, &mut points);
                }
                for points in &mut points {
                    points.sort_by(MixPoint::order);
                }
                points
            })
            .collect()
    }

    /// Whether a volume or pan change is marked for all tracks.
    fn marks_all_tracks(&self) -> bool {
        let measures = self.tracks.iter().flat_map(|track| &track.measures);
        let voices = measures.flat_map(|measure| &measure.voices);
        voices.flat_map(|voice| &voice.beats).any(|beat| {
            let change = beat.effect.mix_table_change.as_ref();
            change.is_some_and(|change| {
                TARGETS
                    .iter()
                    .any(|&target| item(change, target).is_some_and(|item| item.all_tracks))
            })
        })
    }

    /// Puts the points into the beats' mix tables, as GP3-5 write them: each on the beat
    /// nearest its place, a gradual one with the beats it takes. Tables that already say
    /// what the points do (a song read from such a file) stay as they are, unless one is
    /// marked for all tracks and the format has no such mark (`has_marks`).
    pub(crate) fn apply_mix_points_to_tables(&mut self, has_marks: bool) {
        let same = self
            .tracks
            .iter()
            .zip(self.tracks_points())
            .all(|(track, bars)| {
                let mut measures = track.measures.iter().zip(&bars);
                measures.all(|(measure, points)| measure.mix_points == *points)
            });
        if same && (has_marks || !self.marks_all_tracks()) {
            return;
        }
        for track in &mut self.tracks {
            for (_, beat) in tables(track) {
                if let Some(change) = &mut beat.effect.mix_table_change {
                    change.volume = None;
                    change.balance = None;
                }
                drop_empty(beat);
            }
            for target in TARGETS {
                write_points(track, target);
            }
        }
    }
}

/// Takes a mix table that changes nothing off its beat.
pub(crate) fn drop_empty(beat: &mut Beat) {
    if beat.effect.mix_table_change == Some(MixTableChange::default()) {
        beat.effect.mix_table_change = None;
    }
}

/// Writes one value's points into the mix tables of `track`.
fn write_points(track: &mut Track, target: MixTarget) {
    let bars = bars(track);
    let mut places: Vec<(usize, Place)> = Vec::new();
    for (bar, (measure, &(start, length))) in track.measures.iter().zip(&bars).enumerate() {
        for point in measure.mix_points.iter().filter(|p| p.target == target) {
            let offset = (f64::from(point.position.clamp(0.0, 1.0)) * length as f64).round();
            places.push((
                bar,
                Place {
                    tick: start.saturating_add(offset.to_i64().unwrap_or(0)),
                    value: point.value,
                    gradual: point.gradual,
                },
            ));
        }
    }
    let only: Vec<Place> = places.iter().map(|&(_, place)| place).collect();
    for (index, value, duration) in table_changes(&only) {
        let Some(&(bar, place)) = places.get(index) else {
            continue;
        };
        let (Some(measure), Some(&(start, _))) = (track.measures.get_mut(bar), bars.get(bar))
        else {
            continue;
        };
        let tick = place.tick.saturating_sub(start);
        if let Some(beat) = nearest_beat(&mut measure.voices, tick) {
            let change = beat.effect.mix_table_change.get_or_insert_default();
            *item_mut(change, target) = Some(MixTableItem {
                value: u16::try_from(to_steps(midi_of_share(value))).unwrap_or(0),
                duration,
                all_tracks: false,
            });
        }
    }
}

/// `places` as mix tables have them: which place, the value it changes to and the quarter
/// notes that takes. The end of a gradual change is part of it.
pub(crate) fn table_changes(places: &[Place]) -> Vec<(usize, f32, u8)> {
    let mut changes = Vec::new();
    let mut reached = false;
    for (index, place) in places.iter().enumerate() {
        let next = places.get(index.saturating_add(1));
        let (value, length) = match next {
            Some(next) if place.gradual => (next.value, next.tick.saturating_sub(place.tick)),
            _ if reached => {
                reached = false;
                continue;
            }
            _ => (place.value, 0),
        };
        reached = length > 0;
        let beats = length.saturating_add(DURATION_QUARTER_TIME / 2) / DURATION_QUARTER_TIME;
        let duration = if reached { beats.clamp(1, 127) } else { 0 };
        changes.push((index, value, u8::try_from(duration).unwrap_or(127)));
    }
    changes
}
