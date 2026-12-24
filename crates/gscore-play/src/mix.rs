//! Volume and pan changing within a song: where the played bars cross the points of a
//! track, its strip gets the new values.

use gscore_model::{MeasureIndex, MixTarget, Song, TrackIndex, TrackSound};

use crate::performance::PerformanceMixChange;
use crate::sequence::MeasureSpan;
use crate::tempo::PPQ;

/// How often a gradual change sends its value: every 32nd note.
const STEP: u64 = PPQ as u64 / 8;

/// One value (volume or pan) along the written song.
struct Line {
    /// The mixer's value, in force until the first point.
    start: u8,
    /// Each point's tick in the written song, its value and whether the value moves
    /// gradually to the next.
    points: Vec<(u64, u8, bool)>,
}

impl Line {
    fn new(
        song: &Song,
        track: TrackIndex,
        target: MixTarget,
        start: u8,
        bars: &[(u64, u64)],
    ) -> Self {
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
                    points.push((tick, value, point.gradual));
                }
            }
        }
        Line { start, points }
    }

    fn at(&self, tick: u64) -> u8 {
        let after = self.points.partition_point(|&(at, ..)| at <= tick);
        let from = after.checked_sub(1).and_then(|last| self.points.get(last));
        match (from, self.points.get(after)) {
            (None, _) => self.start,
            (Some(&(from, a, true)), Some(&(to, b, _))) => {
                let done = tick.saturating_sub(from) as f64 / to.saturating_sub(from).max(1) as f64;
                (f64::from(a) + (f64::from(b) - f64::from(a)) * done).round() as u8
            }
            (Some(&(_, value, _)), _) => value,
        }
    }

    /// Whether the value moves gradually somewhere from `start` to `end`.
    fn moves_between(&self, start: u64, end: u64) -> bool {
        self.points
            .iter()
            .zip(self.points.iter().skip(1))
            .any(|(&(from, _, gradual), &(to, ..))| gradual && from < end && to > start)
    }
}

/// The tick of `position` (a share) in a bar of `length` ticks.
fn offset(position: f32, length: u64) -> u64 {
    ((f64::from(position) * length as f64).round() as u64).min(length)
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
    let line = |target, start| Line::new(song, track, target, start, &bars);
    let volume = line(MixTarget::Volume, own.volume);
    let pan = line(MixTarget::Pan, own.pan);
    if volume.points.is_empty() && pan.points.is_empty() {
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
        let points = volume.points.iter().chain(&pan.points);
        let mut ticks: Vec<u64> = points
            .map(|&(tick, ..)| tick)
            .filter(|tick| (bar..end).contains(tick))
            .collect();
        ticks.push(bar);
        if volume.moves_between(bar, end) || pan.moves_between(bar, end) {
            ticks.extend((bar..end).step_by(STEP as usize));
        }
        ticks.sort_unstable();
        for tick in ticks {
            let values = (volume.at(tick), pan.at(tick));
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

#[cfg(test)]
mod tests {
    use super::Line;

    #[test]
    fn a_line_holds_its_values_and_moves_evenly_where_it_is_gradual() {
        let line = Line {
            start: 100,
            points: vec![(960, 40, false), (1920, 40, true), (2880, 80, false)],
        };
        let values = [0, 959, 960, 1919, 1920, 2400, 2880, 9999].map(|tick| line.at(tick));
        assert_eq!(values, [100, 100, 40, 40, 40, 60, 80, 80]);
        assert!(line.moves_between(0, 1921) && line.moves_between(2879, 4000));
        assert!(!line.moves_between(0, 1920) && !line.moves_between(2880, 4000));
    }
}
