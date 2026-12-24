//! Sync points in a share link: automatic points that lie where the steady timing puts
//! them (at the written tempo, on a straight line between the points before and after)
//! are left out of the link, and rebuilt from those two when the link opens.
//!
//! What is left out is decided by rebuilding it: a run of points is dropped only when the
//! rebuild gives back every one of them, so a song synced without steady timing simply
//! keeps its points.

use std::collections::HashMap;

use gscore_model::Song;
use gscore_play::MAX_SYNC_POINTS;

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
                Bar {
                    measure: span.measure.get(),
                    occurrence,
                    written: sequence.tempo.micros_at(span.start) as f64,
                }
            })
            .collect();
        Some(Bars { played, index })
    }

    /// The points the steady timing puts between `a` and `b`: one on the first beat of
    /// each bar between them (one without a note too: every bar shows its marker), its
    /// time in the proportion of its written time. `None` when that is not defined (a point on a later beat, out of order).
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

/// `points` with a point on every played bar between two of them that has none: a bar
/// the automatic sync could not hear (nothing starts in it, a chord held on) gets one at
/// its written place between its neighbours, as an automatic point, so no bar is left
/// without a marker. Points on a later beat are left as they are.
pub(super) fn filled_in(points: Vec<MediaPoint>, song: &Song) -> Vec<MediaPoint> {
    let Some(bars) = Bars::of(song) else {
        return points;
    };
    let mut ordered: Vec<(usize, MediaPoint)> = points
        .iter()
        .filter(|point| point.beat == 0)
        .filter_map(|point| {
            let at = *bars.index.get(&(point.measure, point.occurrence))?;
            Some((at, *point))
        })
        .collect();
    ordered.sort_by_key(|(at, _)| *at);
    let mut added = Vec::new();
    for pair in ordered.windows(2) {
        let [(from, a), (to, b)] = pair else {
            continue;
        };
        if to.saturating_sub(*from) < 2 {
            continue;
        }
        if let Some(between) = bars.between(a, b) {
            added.extend(between);
        }
    }
    if added.is_empty() {
        return points;
    }
    let mut all = points;
    all.extend(added);
    all.truncate(MAX_SYNC_POINTS);
    all.sort_by_key(|point| {
        (
            point.media_micros,
            point.measure,
            point.occurrence,
            point.beat,
        )
    });
    all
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
    /// starting `lead` microseconds into the recording: one on every played bar (one the
    /// sync cannot hear gets its marker placed between its neighbours), the bars at `hand`
    /// (indices into those points) placed by hand. Worked out from the sequence here, not
    /// by [`Bars`].
    fn steady_points(song: &Song, ratio: f64, lead: i64, hand: &[usize]) -> Vec<MediaPoint> {
        let sequence = gscore_play::sync_sequence(song).expect("a sequence");
        let mut passes: HashMap<usize, usize> = HashMap::new();
        let mut points = Vec::new();
        for span in &sequence.measures {
            let pass = passes.entry(span.measure.get()).or_insert(0);
            let occurrence = *pass;
            *pass += 1;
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

    /// A bar the automatic sync cannot hear (nothing starts in it) gets its marker at its
    /// written place between its neighbours, so every bar shows one.
    #[test]
    fn a_bar_without_a_note_gets_its_marker_between_its_neighbours() {
        let mut song =
            gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 4).expect("a song");
        for measure in [0, 2, 3] {
            let at = gscore_model::BeatPosition {
                staff: gscore_model::StaffIndex::new(0),
                track: gscore_model::TrackIndex::new(0),
                measure: gscore_model::MeasureIndex::new(measure),
                voice: gscore_model::VoiceIndex::new(0),
                beat: gscore_model::BeatIndex::new(0),
            };
            let _change = song
                .set_note(
                    at,
                    gscore_model::StringNumber::new(1).expect("a string"),
                    gscore_model::Fret::new(3).expect("a fret"),
                )
                .expect("a note");
        }
        let point = |measure: usize, media_micros: i64, auto: bool| MediaPoint {
            measure,
            beat: 0,
            occurrence: 0,
            media_micros,
            auto,
        };
        // Bars 0, 2 and 3 heard; bar 1 has nothing to hear.
        let points = vec![
            point(0, 1_000_000, true),
            point(2, 5_000_000, false),
            point(3, 7_000_000, true),
        ];
        let filled = filled_in(points.clone(), &song);
        assert_eq!(filled.len(), 4, "{filled:?}");
        let added = filled
            .iter()
            .find(|point| point.measure == 1)
            .expect("bar 1's marker");
        assert!(added.auto);
        // Halfway between bars 0 and 2 (all bars equally long).
        assert!(
            (added.media_micros - 3_000_000).abs() <= 1,
            "{}",
            added.media_micros
        );
        // The others stay as they were.
        for point in &points {
            assert!(filled.contains(point));
        }
        // Nothing to fill: unchanged.
        assert_eq!(filled_in(filled.clone(), &song), filled);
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
        // (The seventh point is on measure 5: the song's bar without a note has one too.)
        assert!(
            media.contains(r#""packed_points":[[0,2500],[5,"#),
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
            super::super::files::with_song_state(super::super::files::with_link_sync_points(read));
        let state = MediaState::of_song(&opened).expect("a media state");
        assert_rebuilt(&state.points, &points);
        // The Guitar Pro 8 sync points are made from every point.
        assert_eq!(opened.embedded_sync_points().count(), points.len());
    }
}
