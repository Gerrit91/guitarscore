//! Volume and pan changing within a song: where the played bars cross the points of a
//! track, its strip gets the new values.

use gscore_model::{MasterMix, MeasureIndex, MixPoint, MixTarget, Song, TrackIndex, TrackSound};

use crate::line::Line;
use crate::performance::PerformanceMixChange;
use crate::sequence::{MeasureSpan, Sequence};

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
                // A pickup bar ends before what is written after its notes.
                tick: span
                    .start
                    .saturating_add(tick.saturating_sub(bar))
                    .min(span.end),
                volume: values.0,
                pan: values.1,
            });
        }
    }
    changes
}

/// A track's own volume and pan (without the master's), or the master's, where points set them; `None`
/// for one without points, which stays the mixer's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AutomatedMix {
    /// The volume in force (0-127).
    pub volume: Option<u8>,
    /// The pan in force (0-127, 64 is the middle).
    pub pan: Option<u8>,
}

/// What the mixer's sliders show while a song plays.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AutomatedSong {
    /// Every track, in the song's order.
    pub tracks: Vec<AutomatedMix>,
    /// The master.
    pub master: AutomatedMix,
}

impl Sequence {
    /// What the volume and pan changes of every track and the master of `song` (the song this
    /// sequence was made from) have reached at `tick`: what the mixer's sliders show there.
    pub fn automated_mix(&self, song: &Song, tick: u64) -> AutomatedSong {
        let bars = crate::timeline::written_bars(song);
        // The played place as a place in the written song.
        let written = self.measure_at(tick).and_then(|span| {
            let &(bar, length) = bars.get(span.measure.get())?;
            let within = tick.saturating_sub(span.start);
            // At the bar's very end the next bar's values would hold.
            Some(bar.saturating_add(within.min(length.saturating_sub(1))))
        });
        let master = song.master_mix();
        let master_value = |target, start| {
            let points = song.master_points(target);
            let points = (!points.is_empty()).then(|| line(start, points, &bars))?;
            Some(midi(points.at(written?)))
        };
        let master = AutomatedMix {
            volume: master_value(MixTarget::Volume, master.volume),
            pan: master_value(MixTarget::Pan, master.pan),
        };
        let tracks = (0..song.track_count())
            .map(TrackIndex::new)
            .map(|track| {
                let (Some(written), Some(own)) = (written, song.track_sound(track)) else {
                    return AutomatedMix::default();
                };
                let value = |target, start| {
                    let points = track_points(song, track, target);
                    let points = (!points.is_empty()).then(|| line(start, points, &bars))?;
                    Some(midi(points.at(written)))
                };
                AutomatedMix {
                    volume: value(MixTarget::Volume, own.volume),
                    pan: value(MixTarget::Pan, own.pan),
                }
            })
            .collect();
        AutomatedSong { tracks, master }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
    use super::*;
    use crate::tempo::PPQ;

    #[test]
    fn fixed_faders_replace_the_mixers_values_and_their_automation() {
        let mut song = gscore_model::testing::song(&[&[64], &[59]], 4).unwrap();
        let track = TrackIndex::new(0);
        let _ = song.set_track_volume(track, 50).unwrap();
        let _ = song.set_track_pan(track, 10).unwrap();
        for (target, value) in [(MixTarget::Volume, 20), (MixTarget::Pan, 120)] {
            let point = MixPoint {
                position: 0.0,
                target,
                value,
                gradual: false,
            };
            let _ = song
                .set_mix_point(track, MeasureIndex::new(1), point)
                .unwrap();
        }
        let sequence = Sequence::new(&song, None).unwrap();
        let second = sequence.measures[1].start;
        let at = |sequence: &Sequence, tick| {
            let sound = sequence.performance.tracks[0].sound_at(tick);
            (sound.volume, sound.pan)
        };
        assert_eq!(
            [at(&sequence, 0), at(&sequence, second)],
            [(50, 10), (20, 120)]
        );
        let middle = sequence.clone().with_faders_at(None, Some(64));
        assert_eq!([at(&middle, 0), at(&middle, second)], [(50, 64), (20, 64)]);
        let full = sequence.clone().with_faders_at(Some(127), Some(64));
        assert_eq!([at(&full, 0), at(&full, second)], [(127, 64); 2]);
        // The messages the synthesizer gets say the same.
        let volumes: Vec<u8> = full
            .events
            .iter()
            .filter_map(|event| match event.event {
                crate::MidiEvent::Control {
                    controller: crate::controller::VOLUME,
                    value,
                    ..
                } => Some(value),
                _ => None,
            })
            .collect();
        assert!(!volumes.is_empty() && volumes.iter().all(|&volume| volume == 127));
        assert_eq!(sequence.clone().with_faders_at(None, None), sequence);
    }

    #[test]
    fn the_sliders_follow_the_points_of_the_bar_played_also_after_a_jump_back() {
        let mut song = gscore_model::testing::song(&[&[64], &[59], &[55]], 4).unwrap();
        let track = TrackIndex::new(0);
        let point = |position, value, gradual| MixPoint {
            position,
            target: MixTarget::Volume,
            value,
            gradual,
        };
        // Bar 2 falls from 100 to 20 over its first half; the song's first two bars repeat.
        for point in [point(0.0, 100, true), point(0.5, 20, false)] {
            let _ = song
                .set_mix_point(track, MeasureIndex::new(1), point)
                .unwrap();
        }
        let repeat = gscore_model::Repeat {
            end_repeats: Some(1),
            ..Default::default()
        };
        let _ = song.set_repeat(MeasureIndex::new(1), repeat).unwrap();
        let sequence = Sequence::new(&song, None).unwrap();
        let mixer = song.track_sound(track).unwrap().volume;
        let bars = sequence.measures.clone();
        let played: Vec<usize> = bars.iter().map(|span| span.measure.get()).collect();
        assert_eq!(played[..5], [0, 1, 0, 1, 2]);
        let at = |bar: usize, beats: u64| {
            let tick = bars[bar].start + beats * u64::from(PPQ);
            let mix = sequence.automated_mix(&song, tick).tracks[0];
            assert_eq!(mix.pan, None, "the pan has no points");
            mix.volume.unwrap()
        };
        assert_eq!(
            [at(0, 0), at(1, 0), at(1, 1), at(1, 2)],
            [mixer, 100, 60, 20]
        );
        // Back in bar 1 it is the mixer's again, as it is heard.
        assert_eq!([at(2, 0), at(3, 1), at(4, 3)], [mixer, 60, 20]);
        // The master follows its own points.
        let _ = song
            .set_master_point(MeasureIndex::new(1), point(0.0, 40, false))
            .unwrap();
        let master = |bar: usize| sequence.automated_mix(&song, bars[bar].start).master;
        let start = song.master_mix().volume;
        assert_eq!(
            [0, 1].map(|bar| master(bar).volume),
            [Some(start), Some(40)]
        );
        assert_eq!(master(1).pan, None);
    }
}
