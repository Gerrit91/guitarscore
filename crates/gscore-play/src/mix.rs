//! Volume and pan changing within a song: where the played bars cross the points of a
//! track, its strip gets the new values.

use gscore_model::{MasterMix, MeasureIndex, MixPoint, MixTarget, Song, TrackIndex, TrackSound};

use crate::line::Line;
use crate::performance::PerformanceMixChange;
use crate::sequence::MeasureSpan;

/// The written bars: the first tick and length of each.
type Bars = [(u64, u64)];

/// One value (a track's or the master's volume or pan) along the written song: `start`
/// before the first of `points`.
fn line(
    start: u8,
    points: impl IntoIterator<Item = (MeasureIndex, MixPoint)>,
    bars: &Bars,
) -> Line {
    let point = |(bar, point): (MeasureIndex, MixPoint)| {
        let &(bar_start, length) = bars.get(bar.get())?;
        let tick = bar_start.saturating_add(offset(point.position, length));
        // A gradual change from the song's start begins at the mixer's value.
        let value = if tick == 0 && point.gradual {
            start
        } else {
            point.value
        };
        Some((tick, f64::from(value), point.gradual))
    };
    Line::new(
        f64::from(start),
        points.into_iter().filter_map(point).collect(),
    )
}

/// The points of `target` on `track` that are heard.
fn track_points(
    song: &Song,
    track: TrackIndex,
    target: MixTarget,
) -> Vec<(MeasureIndex, MixPoint)> {
    if !song.mix_points_play(track, target) {
        return Vec::new();
    }
    let bars = (0..song.measure_count()).map(MeasureIndex::new);
    bars.flat_map(|bar| {
        let points = song.mix_points(track, bar).into_iter();
        points.map(move |point| (bar, point))
    })
    .filter(|(_, point)| point.target == target)
    .collect()
}

/// The tick of `position` (a share) in a bar of `length` ticks.
fn offset(position: f32, length: u64) -> u64 {
    ((f64::from(position) * length as f64).round() as u64).min(length)
}

fn midi(value: f64) -> u8 {
    value.round() as u8
}

/// Where the volume and pan of `track` change while `measures` are played, by its own
/// changes and the master's. A bar has the values written there each time it is played, also
/// after a jump back.
pub(crate) fn mix_changes(
    song: &Song,
    track: TrackIndex,
    measures: &[MeasureSpan],
) -> Vec<PerformanceMixChange> {
    let Some(own) = song.track_sound(track) else {
        return Vec::new();
    };
    let start = song.master_mix();
    let bars = crate::timeline::written_bars(song);
    let track_line = |target, start| line(start, track_points(song, track, target), &bars);
    let master_line = |target, start| line(start, song.master_points(target), &bars);
    let volume = track_line(MixTarget::Volume, own.volume);
    let pan = track_line(MixTarget::Pan, own.pan);
    let master_volume = master_line(MixTarget::Volume, start.volume);
    let master_pan = master_line(MixTarget::Pan, start.pan);
    let lines = [&volume, &pan, &master_volume, &master_pan];
    if lines.iter().all(|line| line.is_empty()) {
        return Vec::new();
    }
    let played_at = |tick| {
        let master = MasterMix {
            volume: midi(master_volume.at(tick)),
            pan: midi(master_pan.at(tick)),
        };
        let sound = master.apply(TrackSound {
            volume: midi(volume.at(tick)),
            pan: midi(pan.at(tick)),
            ..own
        });
        (sound.volume, sound.pan)
    };
    let own = start.apply(own);
    let mut current = (own.volume, own.pan);
    let mut changes = Vec::new();
    for span in measures {
        let Some(&(bar, length)) = bars.get(span.measure.get()) else {
            continue;
        };
        let end = bar.saturating_add(length);
        let mut ticks = vec![bar];
        for line in lines {
            ticks.extend(line.ticks_between(bar, end));
        }
        ticks.sort_unstable();
        for tick in ticks {
            let values = played_at(tick);
            if values == current {
                continue;
            }
            current = values;
            changes.push(PerformanceMixChange {
                tick: span.start.saturating_add(tick.saturating_sub(bar)),
                volume: values.0,
                pan: values.1,
            });
        }
    }
    changes
}
