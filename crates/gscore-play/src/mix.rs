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
/// changes and the master's. After a repeat or a jump they follow the same rule as the
/// tempo (see [`Line::held`]).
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
    let held = lines.map(|line| line.held(measures, &bars));
    let played_at = |index: usize, bar: u64, tick: u64| {
        let value = |line: &Line, held: &[Option<f64>]| {
            midi(line.played_at(held.get(index).copied().flatten(), bar, tick))
        };
        let [volume_held, pan_held, master_volume_held, master_pan_held] = &held;
        let master = MasterMix {
            volume: value(&master_volume, master_volume_held),
            pan: value(&master_pan, master_pan_held),
        };
        let sound = master.apply(TrackSound {
            volume: value(&volume, volume_held),
            pan: value(&pan, pan_held),
            ..own
        });
        (sound.volume, sound.pan)
    };
    let own = start.apply(own);
    let mut current = (own.volume, own.pan);
    let mut changes = Vec::new();
    for (index, span) in measures.iter().enumerate() {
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
            let values = played_at(index, bar, tick);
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
        // The played bars up to the one at `tick`, and the place in it as one in the written
        // song.
        let index = self
            .measures
            .partition_point(|span| span.end <= tick)
            .min(self.measures.len().saturating_sub(1));
        let played = self.measures.get(..=index).unwrap_or_default();
        let place = played.last().and_then(|span| {
            let &(bar, length) = bars.get(span.measure.get())?;
            let within = tick.saturating_sub(span.start);
            // At the bar's very end the next bar's values would hold.
            Some((
                bar,
                bar.saturating_add(within.min(length.saturating_sub(1))),
            ))
        });
        let value = |start, points: Vec<(MeasureIndex, MixPoint)>| {
            let (bar, tick) = place.filter(|_| !points.is_empty())?;
            let line = line(start, points, &bars);
            let held = line.held(played, &bars).last().copied().flatten();
            Some(midi(line.played_at(held, bar, tick)))
        };
        let master = song.master_mix();
        let master = AutomatedMix {
            volume: value(master.volume, song.master_points(MixTarget::Volume)),
            pan: value(master.pan, song.master_points(MixTarget::Pan)),
        };
        let tracks = (0..song.track_count())
            .map(TrackIndex::new)
            .map(|track| {
                let Some(own) = song.track_sound(track) else {
                    return AutomatedMix::default();
                };
                AutomatedMix {
                    volume: value(own.volume, track_points(song, track, MixTarget::Volume)),
                    pan: value(own.pan, track_points(song, track, MixTarget::Pan)),
                }
            })
            .collect();
        AutomatedSong { tracks, master }
    }
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::indexing_slicing,
        clippy::arithmetic_side_effects
    )]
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

    /// The volume at the start and at the third beat of every played bar: as it is heard,
    /// which the mixer's slider must show too.
    fn volumes(song: &Song) -> Vec<(usize, u8, u8)> {
        let sequence = Sequence::new(song, None).unwrap();
        let track = &sequence.performance.tracks[0];
        let bars = sequence.measures.iter();
        bars.map(|span| {
            let volumes = [0, 2].map(|beats| {
                let tick = span.start + beats * u64::from(PPQ);
                let shown = sequence.automated_mix(song, tick).tracks[0].volume;
                let heard = track.sound_at(tick).volume;
                assert_eq!(shown, Some(heard), "bar {}", span.measure);
                heard
            });
            (span.measure.get() + 1, volumes[0], volumes[1])
        })
        .collect()
    }

    /// Bars 1 to 6: an intro, a repeated riff, bar 3 as its first ending and bar 4 as its
    /// second. Each of `points` is a change of the volume and of the tempo.
    fn with_endings(points: &[(usize, f32, u8, bool)]) -> Song {
        let mut song = gscore_model::testing::song(&[&[64]], 6).unwrap();
        let track = TrackIndex::new(0);
        let _ = song.set_track_volume(track, 50).unwrap();
        let _ = song.set_tempo(50).unwrap();
        for (bar, start, end_repeats, endings) in [
            (1, true, None, 0),
            (2, false, Some(1), 0b1),
            (3, false, None, 0b10),
        ] {
            let repeat = gscore_model::Repeat {
                start,
                end_repeats,
                endings,
            };
            let _ = song.set_repeat(MeasureIndex::new(bar), repeat).unwrap();
        }
        for &(bar, position, value, gradual) in points {
            let bar = MeasureIndex::new(bar - 1);
            let point = MixPoint {
                position,
                target: MixTarget::Volume,
                value,
                gradual,
            };
            let _ = song.set_mix_point(track, bar, point).unwrap();
            let _ = song
                .set_tempo_point(bar, position, value.into(), gradual)
                .unwrap();
        }
        song
    }

    /// The [`volumes`] of the song with `points`, after a check that the tempo is the same.
    fn heard(points: &[(usize, f32, u8, bool)]) -> Vec<(usize, u8, u8)> {
        let song = with_endings(points);
        let volumes = volumes(&song);
        let sequence = Sequence::new(&song, None).unwrap();
        let bars = sequence.measures.iter();
        let tempos: Vec<_> = bars
            .map(|span| {
                let at = |beats| sequence.tempo.bpm_at(span.start + beats * u64::from(PPQ));
                (span.measure.get() + 1, at(0) as u8, at(2) as u8)
            })
            .collect();
        assert_eq!(tempos, volumes, "the tempo and the volume follow one rule");
        volumes
    }

    #[test]
    fn a_repeat_brings_no_earlier_value_back() {
        assert_eq!(
            heard(&[(3, 0.0, 90, false), (6, 0.0, 70, false)]),
            [
                (1, 50, 50),
                (2, 50, 50),
                (3, 90, 90),
                (2, 90, 90),
                (4, 90, 90),
                (5, 90, 90),
                (6, 70, 70)
            ]
        );
    }

    #[test]
    fn a_change_that_is_jumped_over_is_not_heard_after_it() {
        // The riff ends at 30, both times; the first ending's 90 is skipped the second time.
        let heard = heard(&[(2, 0.5, 30, false), (3, 0.0, 90, false)]);
        assert_eq!(
            heard[2..5],
            [(3, 90, 90), (2, 90, 30), (4, 30, 30)],
            "{heard:?}"
        );
    }

    #[test]
    fn a_gradual_change_over_a_jump_is_heard_as_written() {
        // From 100 in bar 3 down to 20 where bar 5 starts.
        let heard = heard(&[(3, 0.0, 100, true), (5, 0.0, 20, false)]);
        assert_eq!(heard[2], (3, 100, 80));
        assert_eq!(heard[4..], [(4, 60, 40), (5, 20, 20), (6, 20, 20)]);
    }

    #[test]
    fn the_first_bar_has_the_songs_own_value_again() {
        let mut song = with_endings(&[(3, 0.0, 90, false)]);
        let riff = MeasureIndex::new(1);
        let _ = song.set_repeat(riff, Default::default()).unwrap();
        // The repeat goes back to the start now.
        let heard = volumes(&song);
        assert_eq!(heard[2..4], [(3, 90, 90), (1, 50, 50)], "{heard:?}");
        let sequence = Sequence::new(&song, None).unwrap();
        assert_eq!(sequence.tempo.bpm_at(sequence.measures[3].start), 50);
    }
}
