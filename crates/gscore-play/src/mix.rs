//! Volume and pan changing within a song: where the played bars cross the points of a
//! track, its strip gets the new values.

use gscore_model::{MeasureIndex, MixTarget, Song, TrackIndex, TrackSound};

use crate::line::Line;
use crate::performance::PerformanceMixChange;
use crate::sequence::MeasureSpan;

/// One value (volume or pan) of `track` along the written song, `start` before the first
/// point.
fn line(song: &Song, track: TrackIndex, target: MixTarget, start: u8, bars: &[(u64, u64)]) -> Line {
    let mut points = Vec::new();
    if song.mix_points_play(track, target) {
        for (bar, &(bar_start, length)) in bars.iter().enumerate() {
            for point in song.mix_points(track, MeasureIndex::new(bar)) {
                if point.target != target {
                    continue;
                }
                let tick = bar_start.saturating_add(offset(point.position, length));
                // A gradual change from the song's start begins at the mixer's value.
                let value = if tick == 0 && point.gradual {
                    start
                } else {
                    point.value
                };
                points.push((tick, f64::from(value), point.gradual));
            }
        }
    }
    Line::new(f64::from(start), points)
}

/// The tick of `position` (a share) in a bar of `length` ticks.
fn offset(position: f32, length: u64) -> u64 {
    ((f64::from(position) * length as f64).round() as u64).min(length)
}

fn midi(value: f64) -> u8 {
    value.round() as u8
}

/// Where the volume and pan of `track` change while `measures` are played. A bar has the
/// values written there each time it is played, also after a jump back.
pub(crate) fn mix_changes(
    song: &Song,
    track: TrackIndex,
    measures: &[MeasureSpan],
) -> Vec<PerformanceMixChange> {
    let Some(own) = song.track_sound(track) else {
        return Vec::new();
    };
    let bars = crate::timeline::written_bars(song);
    let volume = line(song, track, MixTarget::Volume, own.volume, &bars);
    let pan = line(song, track, MixTarget::Pan, own.pan, &bars);
    if volume.is_empty() && pan.is_empty() {
        return Vec::new();
    }
    let master = song.master_mix();
    let mut current = (own.volume, own.pan);
    let mut changes = Vec::new();
    for span in measures {
        let Some(&(bar, length)) = bars.get(span.measure.get()) else {
            continue;
        };
        let end = bar.saturating_add(length);
        let mut ticks = volume.ticks_between(bar, end);
        ticks.extend(pan.ticks_between(bar, end));
        ticks.push(bar);
        ticks.sort_unstable();
        for tick in ticks {
            let values = (midi(volume.at(tick)), midi(pan.at(tick)));
            if values == current {
                continue;
            }
            current = values;
            let sound = master.apply(TrackSound {
                volume: values.0,
                pan: values.1,
                ..own
            });
            changes.push(PerformanceMixChange {
                tick: span.start.saturating_add(tick.saturating_sub(bar)),
                volume: sound.volume,
                pan: sound.pan,
            });
        }
    }
    changes
}
