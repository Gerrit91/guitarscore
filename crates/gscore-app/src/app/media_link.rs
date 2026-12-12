//! Sync points in a share link: automatic points that lie where the steady timing puts
//! them (at the written tempo, on a straight line between the points before and after)
//! are left out of the link, and rebuilt from those two when the link opens.
//!
//! What is left out is decided by rebuilding it: a run of points is dropped only when the
//! rebuild gives back every one of them, so a song synced without steady timing simply
//! keeps its points.

use std::collections::HashMap;

use gscore_model::Song;
use gscore_play::{MAX_SYNC_POINTS, MidiEvent};

use super::media::MediaPoint;

/// How far a rebuilt point may lie from the one left out (the link's milliseconds
/// included).
const REBUILT_TOLERANCE_MICROS: i64 = 1_500;

/// One played bar of a song.
#[derive(Debug, Clone, Copy)]
struct Bar {
    measure: usize,
    /// Which pass of its measure, zero for the first.
    occurrence: usize,
    /// Where its first beat is played at the written tempo, in microseconds.
    written: f64,
    /// Whether a note starts in it (the automatic sync places no point on a bar without).
    heard: bool,
}

/// A song's played bars, in playing order, and where each (measure, pass) is among them.
struct Bars {
    played: Vec<Bar>,
    index: HashMap<(usize, usize), usize>,
}

impl Bars {
    /// The bars `song` plays, as the automatic sync sees them; `None` when the song does
    /// not play.
    fn of(song: &Song) -> Option<Self> {
        let sequence = gscore_play::sync_sequence(song).ok()?;
        let starts: Vec<u64> = sequence
            .events
            .iter()
            .filter(
                |timed| matches!(timed.event, MidiEvent::NoteOn { velocity, .. } if velocity > 0),
            )
            .map(|timed| timed.tick)
            .collect();
        let mut index = HashMap::new();
        let mut passes: HashMap<usize, usize> = HashMap::new();
        let played = sequence
            .measures
            .iter()
            .enumerate()
            .map(|(at, span)| {
                let pass = passes.entry(span.measure.get()).or_insert(0);
                let occurrence = *pass;
                let _ = index.insert((span.measure.get(), occurrence), at);
                *pass = pass.saturating_add(1);
                let first = starts.partition_point(|&tick| tick < span.start);
                Bar {
                    measure: span.measure.get(),
                    occurrence,
                    written: sequence.tempo.micros_at(span.start) as f64,
                    heard: starts
                        .get(first)
                        .is_some_and(|&tick| tick < span.end.max(span.start.saturating_add(1))),
                }
            })
            .collect();
        Some(Bars { played, index })
    }

    /// The points the steady timing puts between `a` and `b`: one on the first beat of
    /// each bar between them that has a note, its time in the proportion of its written
    /// time. `None` when that is not defined (a point on a later beat, out of order).
    fn between(&self, a: &MediaPoint, b: &MediaPoint) -> Option<Vec<MediaPoint>> {
        if a.beat != 0 || b.beat != 0 {
            return None;
        }
        let from = *self.index.get(&(a.measure, a.occurrence))?;
        let to = *self.index.get(&(b.measure, b.occurrence))?;
        let (start, end) = (self.played.get(from)?.written, self.played.get(to)?.written);
        if to <= from || end <= start {
            return None;
        }
        let span = (b.media_micros - a.media_micros) as f64;
        self.played
            .get(from.saturating_add(1)..to)?
            .iter()
            .filter(|bar| bar.heard)
            .map(|bar| {
                if bar.written <= start || bar.written >= end {
                    return None;
                }
                let share = (bar.written - start) / (end - start);
                Some(MediaPoint {
                    measure: bar.measure,
                    beat: 0,
                    occurrence: bar.occurrence,
                    media_micros: a.media_micros.saturating_add((span * share).round() as i64),
                    auto: true,
                })
            })
            .collect()
    }
}

/// `points` as a link sends them: each kept point, and whether the points between it and
/// the one before were left out (to be rebuilt by [`expanded`]). `as_sent` is how the
/// receiver reads a point's time (the link rounds it).
pub(super) fn thinned(
    points: &[MediaPoint],
    song: &Song,
    as_sent: impl Fn(i64) -> i64,
) -> Vec<(MediaPoint, bool)> {
    let unchanged = || points.iter().map(|point| (*point, false)).collect();
    if points.iter().filter(|point| point.auto).count() < 2 {
        return unchanged();
    }
    let Some(bars) = Bars::of(song) else {
        return unchanged();
    };
    let sent: Vec<MediaPoint> = points
        .iter()
        .map(|point| MediaPoint {
            media_micros: as_sent(point.media_micros),
            ..*point
        })
        .collect();
    // Whether the points between `from` and `to` rebuild from those two, as the
    // receiver will.
    let rebuilds = |from: usize, to: usize| {
        let (Some(a), Some(b), Some(left_out)) = (
            sent.get(from),
            sent.get(to),
            points.get(from.saturating_add(1)..to),
        ) else {
            return false;
        };
        bars.between(a, b).is_some_and(|rebuilt| {
            rebuilt.len() == left_out.len()
                && rebuilt.iter().zip(left_out).all(|(rebuilt, point)| {
                    point.auto
                        && (rebuilt.measure, rebuilt.beat, rebuilt.occurrence)
                            == (point.measure, point.beat, point.occurrence)
                        && (rebuilt.media_micros - point.media_micros).abs()
                            <= REBUILT_TOLERANCE_MICROS
                })
        })
    };
    let mut kept = Vec::new();
    let mut at = 0;
    let mut filled = false;
    while let Some(point) = points.get(at) {
        kept.push((*point, filled));
        // The farthest point the run from here rebuilds up to (a run that fails once is
        // not tried longer).
        let farthest = (at.saturating_add(2)..points.len())
            .take_while(|&to| rebuilds(at, to))
            .last();
        (at, filled) = match farthest {
            Some(to) => (to, true),
            None => (at.saturating_add(1), false),
        };
    }
    kept
}

/// The points a link sent ([`thinned`]), with the ones it left out rebuilt; at most
/// [`MAX_SYNC_POINTS`].
pub(super) fn expanded(sent: &[(MediaPoint, bool)], song: &Song) -> Vec<MediaPoint> {
    let bars = if sent.iter().any(|(_, filled)| *filled) {
        Bars::of(song)
    } else {
        None
    };
    let mut points: Vec<MediaPoint> = Vec::with_capacity(sent.len());
    for &(point, filled) in sent {
        if points.len() >= MAX_SYNC_POINTS {
            break;
        }
        if filled
            && let (Some(bars), Some(before)) = (bars.as_ref(), points.last())
            && let Some(rebuilt) = bars.between(before, &point)
        {
            let room = MAX_SYNC_POINTS
                .saturating_sub(points.len())
                .saturating_sub(1);
            points.extend(rebuilt.into_iter().take(room));
        }
        points.push(point);
    }
    points
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_song(bytes: &[u8]) -> Song {
        gscore_io::import_guitar_pro_from_bytes(bytes)
            .expect("a test song")
            .song
    }

    /// The points a steady sync gives `song` played `ratio` times as slow as written,
    /// starting `lead` microseconds into the recording: one on every played bar with a
    /// note, the bars at `hand` (indices into those points) placed by hand. Worked out from
    /// the sequence here, not by [`Bars`].
    fn steady_points(song: &Song, ratio: f64, lead: i64, hand: &[usize]) -> Vec<MediaPoint> {
        let sequence = gscore_play::sync_sequence(song).expect("a sequence");
        let mut passes: HashMap<usize, usize> = HashMap::new();
        let mut points = Vec::new();
        for span in &sequence.measures {
            let pass = passes.entry(span.measure.get()).or_insert(0);
            let occurrence = *pass;
            *pass += 1;
            let has_note = sequence.events.iter().any(|timed| {
                matches!(timed.event, MidiEvent::NoteOn { velocity, .. } if velocity > 0)
                    && (span.start..span.end).contains(&timed.tick)
            });
            if !has_note {
                continue;
            }
            let written = sequence.tempo.micros_at(span.start) as f64;
            points.push(MediaPoint {
                measure: span.measure.get(),
                beat: 0,
                occurrence,
                media_micros: lead + (written * ratio).round() as i64,
                auto: !hand.contains(&points.len()),
            });
        }
        points
    }

    fn as_sent(micros: i64) -> i64 {
        micros.saturating_add(500).div_euclid(1000) * 1000
    }

    fn assert_rebuilt(rebuilt: &[MediaPoint], points: &[MediaPoint]) {
        assert_eq!(rebuilt.len(), points.len());
        for (rebuilt, point) in rebuilt.iter().zip(points) {
            assert_eq!(
                (
                    rebuilt.measure,
                    rebuilt.beat,
                    rebuilt.occurrence,
                    rebuilt.auto
                ),
                (point.measure, point.beat, point.occurrence, point.auto)
            );
            assert!((rebuilt.media_micros - point.media_micros).abs() <= REBUILT_TOLERANCE_MICROS);
        }
    }

    #[test]
    fn a_steady_syncs_points_between_hand_points_are_left_out_and_rebuilt() {
        for bytes in [
            include_bytes!("../../../../testdata/basic/multi_staff.gp").as_slice(),
            include_bytes!("../../../../testdata/basic/staff.gp").as_slice(),
        ] {
            let song = test_song(bytes);
            let points = steady_points(&song, 1.07, 1_234_567, &[0, 4]);
            assert!(points.len() >= 9, "{} played bars", points.len());
            let sent = thinned(&points, &song, as_sent);
            // The first point, the second hand point, the last: the rest lie on the line.
            let kept: Vec<usize> = sent
                .iter()
                .map(|(point, _)| points.iter().position(|p| p == point).expect("a point"))
                .collect();
            assert_eq!(kept, vec![0, 4, points.len() - 1]);
            assert_eq!(
                sent.iter().map(|(_, filled)| *filled).collect::<Vec<_>>(),
                vec![false, true, true]
            );
            assert_rebuilt(&expanded(&sent, &song), &points);
        }
    }

    #[test]
    fn points_off_the_steady_line_stay_in_the_link() {
        let song = test_song(include_bytes!("../../../../testdata/basic/staff.gp"));
        let mut points = steady_points(&song, 0.93, 0, &[0]);
        // A free sync: the band drags one bar by 20 ms, and one bar is placed on beat 2.
        points[5].media_micros += 20_000;
        points[9].beat = 1;
        let sent = thinned(&points, &song, as_sent);
        let kept: Vec<usize> = sent
            .iter()
            .map(|(point, _)| points.iter().position(|p| p == point).expect("a point"))
            .collect();
        // Runs end before the dragged bar and around the one on beat 2.
        for index in [4, 5, 6, 8, 9, 10] {
            assert!(kept.contains(&index), "{index} kept: {kept:?}");
        }
        assert_rebuilt(&expanded(&sent, &song), &points);
        // A point placed by hand is never left out, nor are points that do not line up.
        let free: Vec<MediaPoint> = points
            .iter()
            .enumerate()
            .map(|(index, point)| MediaPoint {
                media_micros: point.media_micros + (index as i64 % 2) * 7_000,
                ..*point
            })
            .collect();
        assert!(
            thinned(&free, &song, as_sent)
                .iter()
                .all(|(_, filled)| !filled)
        );
    }

    #[test]
    fn a_damaged_link_rebuilds_nothing_it_cannot() {
        let song = test_song(include_bytes!("../../../../testdata/basic/staff.gp"));
        let point = |measure: usize, beat: usize, micros: i64| MediaPoint {
            measure,
            beat,
            occurrence: 0,
            media_micros: micros,
            auto: true,
        };
        // Out of order, on a later beat, a measure the song does not have: kept as sent.
        for sent in [
            vec![(point(6, 0, 0), false), (point(2, 0, 9_000_000), true)],
            vec![(point(0, 1, 0), false), (point(6, 0, 9_000_000), true)],
            vec![(point(0, 0, 0), false), (point(600, 0, 9_000_000), true)],
            vec![(point(3, 0, 0), true)],
        ] {
            let points: Vec<MediaPoint> = sent.iter().map(|(point, _)| *point).collect();
            assert_eq!(expanded(&sent, &song), points);
        }
    }

    #[test]
    fn a_link_from_a_steady_sync_opens_with_every_point() {
        use super::super::media::{MediaState, VideoLink, shareable};
        use super::super::song_state::{SongState, encode_for_link};

        let song = test_song(include_bytes!("../../../../testdata/basic/staff.gp"));
        let points = steady_points(&song, 1.13, 2_500_000, &[0, 6]);
        let state = MediaState {
            videos: vec![VideoLink {
                video: "aB3_dE5-gH7".to_owned(),
                title: String::new(),
                offset_micros: 0,
            }],
            points: points.clone(),
            ..MediaState::default()
        };
        let media = shareable(Some(state.to_json()), &song).expect("shareable");
        // Three points travel (and the video), flagged where the others were left out.
        assert!(
            media.contains(r#""packed_points":[[0,2500],[6,"#),
            "{media}"
        );
        assert_eq!(media.matches('[').count(), 5, "{media}");
        let state = SongState::new(Vec::new(), Default::default(), Vec::new(), Some(media));
        let shared = song
            .clone()
            .with_notes(encode_for_link(Vec::<String>::new(), state.as_ref()));
        let payload = gscore_io::share_bytes(&shared).expect("shared");
        let read = gscore_io::import_shared_bytes(&payload).expect("read").song;
        let opened =
            super::super::files::as_written(super::super::files::with_link_sync_points(read));
        let state = MediaState::of_song(&opened).expect("a media state");
        assert_rebuilt(&state.points, &points);
        // The Guitar Pro 8 sync points are made from every point.
        assert_eq!(opened.embedded_sync_points().count(), points.len());
    }
}
