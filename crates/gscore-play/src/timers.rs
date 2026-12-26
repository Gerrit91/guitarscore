//! The times Guitar Pro's timers show: when a beat is first played.

use gscore_model::{Duration, MeasureIndex, Song};

use crate::sequence::ticks;
use crate::timeline::Timeline;

/// When each beat with a timer is first played: its bar, where in the bar it starts (whole
/// notes), and the seconds since the song's start. Beats never played have none.
pub fn timers(song: &Song) -> Vec<(MeasureIndex, Duration, u64)> {
    let mut places: Vec<(MeasureIndex, Duration)> = Vec::new();
    for staff in song.tracks().flat_map(|track| track.all_staves()) {
        for measure in staff.measures() {
            for voice in measure.voices() {
                let Ok(mut onset) = Duration::new(0, 1) else {
                    continue;
                };
                for beat in voice.beats() {
                    if beat.has_timer() {
                        places.push((measure.index(), onset));
                    }
                    if beat.kind() == gscore_model::BeatKind::Empty || beat.is_grace() {
                        continue;
                    }
                    let end = beat.duration().and_then(|length| onset.checked_add(length));
                    onset = end.unwrap_or(onset);
                }
            }
        }
    }
    if places.is_empty() {
        return Vec::new();
    }
    places.sort_unstable();
    places.dedup();
    let Ok(timeline) = Timeline::new(song) else {
        return Vec::new();
    };
    let time = |(measure, onset): (MeasureIndex, Duration)| {
        let mut played = timeline.measures.iter();
        let span = played.find(|span| span.measure == measure)?;
        let tick = span.start.saturating_add(ticks(onset)).min(span.end);
        Some((measure, onset, timeline.micros_at(tick) / 1_000_000))
    };
    places.into_iter().filter_map(time).collect()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use gscore_model::testing::{TestNote, song_with_notes};
    use gscore_model::{BeatEffect, BeatIndex, BeatPosition, Repeat, StaffIndex};
    use gscore_model::{TrackIndex, VoiceIndex};

    #[test]
    fn a_timer_counts_repeats_and_shows_the_first_pass() {
        let note = [TestNote::new(1, 5)];
        let mut song = song_with_notes(&[(4, &note[..]); 4]).unwrap();
        let _ = song.insert_measure(MeasureIndex::new(1)).unwrap();
        let _ = song.set_tempo(60).unwrap();
        assert!(timers(&song).is_empty());
        let repeat = Repeat {
            start: true,
            end_repeats: Some(1),
            ..Repeat::default()
        };
        let _ = song.set_repeat(MeasureIndex::new(0), repeat).unwrap();
        for (measure, beat) in [(0, 2), (1, 0)] {
            let at = BeatPosition {
                track: TrackIndex::new(0),
                staff: StaffIndex::new(0),
                measure: MeasureIndex::new(measure),
                voice: VoiceIndex::new(0),
                beat: BeatIndex::new(beat),
            };
            let _ = song.set_beat_effect(at, BeatEffect::Timer(true)).unwrap();
        }
        // The first bar is played twice before the second one.
        let seconds: Vec<u64> = timers(&song).iter().map(|timer| timer.2).collect();
        assert_eq!(seconds, [2, 8]);
    }
}
