//! Sync points inside a bar. A linked recording's point names a beat of the first track by
//! its number, and such a point belongs to the note there: it goes along when beats come or
//! go before it. A point whose note goes, or whose track is no longer the first, keeps its
//! time in the bar instead. A point on a bar's start belongs to the bar (`anchors.rs`).
//!
//! An edit can take several steps: a paste deletes the old beats one by one and inserts the
//! new ones. So the points are held from before the first step until after the last:
//! meanwhile each one's `onset` says when its beat started, and its `beat` is null once the
//! note is gone.

use std::cmp::Ordering;

use serde_json::{Value, json};

use super::anchors::Anchors;
use super::{Change, ChangeKind};
use crate::duration::Duration;
use crate::error::ModelError;
use crate::position::{BeatIndex, BeatPosition, MeasureIndex, StaffIndex, TrackIndex, VoiceIndex};
use crate::song::Song;

impl Song {
    /// Makes `edit`, one step or several, and keeps the sync points inside bars with their
    /// notes. An edit inside another is part of that one.
    pub fn keep_sync_points(
        &mut self,
        edit: impl FnOnce(&mut Song) -> Result<Change, ModelError>,
    ) -> Result<Change, ModelError> {
        let Some(held) = held(self) else {
            return edit(self);
        };
        let before = Anchors::of(self);
        let _ = self.replace_media_state(Some(held.to_string()));
        let change = edit(self).inspect_err(|_| before.restore(self))?;
        settle(self);
        Ok(Change {
            kind: ChangeKind::WithAnchors {
                change: Box::new(change),
                before: Box::new(before),
            },
        })
    }
}

/// The media state with each point inside a bar held; `None` if there is no such point, or
/// they are held already.
fn held(song: &Song) -> Option<Value> {
    let mut state: Value = serde_json::from_str(song.media_state()?).ok()?;
    let mut any = false;
    for point in state.get_mut("points")?.as_array_mut()? {
        let point = point.as_object_mut()?;
        if point.contains_key("onset") {
            return None;
        }
        let number = |key| point.get(key).and_then(Value::as_u64).unwrap_or(0);
        let (Ok(bar), Ok(beat)) = (
            usize::try_from(number("measure")),
            usize::try_from(number("beat")),
        ) else {
            continue;
        };
        if beat == 0 {
            continue;
        }
        if let Ok(Some(onset)) = song.beat_onset(on_first_track(bar, beat)) {
            let onset = json!([onset.numerator(), onset.denominator()]);
            let _ = point.insert("onset".to_owned(), onset);
            any = true;
        }
    }
    any.then_some(state)
}

/// `beat` of `bar` where the sync points count: voice 1 of the first track.
fn on_first_track(bar: usize, beat: usize) -> BeatPosition {
    BeatPosition {
        track: TrackIndex::new(0),
        staff: StaffIndex::new(0),
        measure: MeasureIndex::new(bar),
        voice: VoiceIndex::new(0),
        beat: BeatIndex::new(beat),
    }
}

/// Gives each held point with a note the beat number `follow` says, from its bar and beat;
/// `None` for a note that is gone.
fn renumber(song: &mut Song, follow: impl Fn(usize, usize) -> Option<usize>) {
    let state = song
        .media_state()
        .and_then(|state| serde_json::from_str(state).ok());
    let Some(mut state): Option<Value> = state else {
        return;
    };
    let mut any = false;
    let points = state.get_mut("points").and_then(Value::as_array_mut);
    for point in points.into_iter().flatten() {
        if point.get("onset").is_none() {
            continue;
        }
        if let (Some(bar), Some(beat)) = (number(point, "measure"), number(point, "beat"))
            && let Some(slot) = point.get_mut("beat")
        {
            *slot = json!(follow(bar, beat));
            any = true;
        }
    }
    // Without a held point the state stays as it is, to the letter: nothing would undo it.
    if any {
        let _ = song.replace_media_state(Some(state.to_string()));
    }
}

/// The held points after `count` beats were inserted before `at`.
pub(super) fn inserted(song: &mut Song, at: BeatPosition, count: usize) {
    if at == on_first_track(at.measure.get(), at.beat.get()) {
        renumber(song, |bar, beat| {
            let moves = bar == at.measure.get() && beat >= at.beat.get();
            Some(if moves {
                beat.saturating_add(count)
            } else {
                beat
            })
        });
    }
}

/// The held points after the beat `at` was deleted.
pub(super) fn deleted(song: &mut Song, at: BeatPosition) {
    if at == on_first_track(at.measure.get(), at.beat.get()) {
        renumber(song, |bar, beat| {
            if bar != at.measure.get() {
                return Some(beat);
            }
            match beat.cmp(&at.beat.get()) {
                Ordering::Less => Some(beat),
                Ordering::Equal => None,
                Ordering::Greater => Some(beat.saturating_sub(1)),
            }
        });
    }
}

/// The held points after the voice at `at` was written anew: they keep their time in the bar.
pub(super) fn rewritten(song: &mut Song, at: BeatPosition) {
    if at == on_first_track(at.measure.get(), at.beat.get()) {
        renumber(song, |bar, beat| (bar != at.measure.get()).then_some(beat));
    }
}

/// The held points after another track became the first.
pub(super) fn first_track_changed(song: &mut Song) {
    renumber(song, |_, _| None);
}

/// The whole number `key` of `point`, if it has one.
fn number(point: &Value, key: &str) -> Option<usize> {
    let value = point.get(key).and_then(Value::as_u64)?;
    usize::try_from(value).ok()
}

/// Ends the holding. A point without its note goes to the beat that sounds at its time, and
/// its time in the recording back to that beat's start at the written tempo. One that would
/// then share a beat with another, or be out of order with it, is dropped.
fn settle(song: &mut Song) {
    let state = song
        .media_state()
        .and_then(|state| serde_json::from_str(state).ok());
    let Some(mut state): Option<Value> = state else {
        return;
    };
    let Some(points) = state.get_mut("points").and_then(Value::as_array_mut) else {
        return;
    };
    // Those that stay whatever happens, then those with their note, then the others.
    let rank = |point: &Value| match (point.get("onset"), number(point, "beat")) {
        (None, _) => 0,
        (Some(_), Some(_)) => 1,
        (Some(_), None) => 2,
    };
    let mut order: Vec<usize> = (0..points.len()).collect();
    order.sort_by_key(|&index| points.get(index).map(rank));
    let mut kept: Vec<usize> = Vec::with_capacity(points.len());
    for index in order {
        let Some(point) = points.get_mut(index) else {
            continue;
        };
        let onset = point
            .as_object_mut()
            .and_then(|point| point.remove("onset"));
        if onset.is_some() {
            if number(point, "beat").is_none() {
                place(song, point, onset.as_ref());
            }
            let clashes = |other: &usize| {
                points
                    .get(index)
                    .zip(points.get(*other))
                    .is_some_and(|(point, other)| clash(point, other))
            };
            if kept.iter().any(clashes) {
                continue;
            }
        }
        kept.push(index);
    }
    let mut index = 0_usize;
    points.retain(|_| {
        let stays = kept.contains(&index);
        index = index.saturating_add(1);
        stays
    });
    let _ = song.replace_media_state(Some(state.to_string()));
}

/// Puts `point` on the first track's beat that sounds at `onset`.
fn place(song: &Song, point: &mut Value, onset: Option<&Value>) {
    let part = |index| {
        onset
            .and_then(|onset| onset.get(index))
            .and_then(Value::as_u64)
    };
    let onset = part(0).zip(part(1));
    let onset = onset.and_then(|(num, den)| Duration::new(num, den).ok());
    let bar = number(point, "measure").unwrap_or(0);
    let (beat, since) = onset
        .and_then(|onset| sounding_beat(song, bar, onset))
        .unwrap_or((0, Duration::ZERO));
    let back = written_micros(song.tempo_at(MeasureIndex::new(bar)), since);
    let time = point.get("media_micros").and_then(Value::as_i64);
    if let Some(point) = point.as_object_mut() {
        let _ = point.insert("beat".to_owned(), json!(beat));
        if let Some(time) = time {
            let _ = point.insert("media_micros".to_owned(), json!(time.saturating_sub(back)));
        }
    }
}

/// Whether two points of one pass of a bar name the same beat, or the later beat the
/// earlier time.
fn clash(point: &Value, other: &Value) -> bool {
    let of = |point: &Value, key| number(point, key).unwrap_or(0);
    let time = |point: &Value| point.get("media_micros").and_then(Value::as_i64);
    if ["measure", "occurrence"]
        .iter()
        .any(|key| of(point, key) != of(other, key))
    {
        return false;
    }
    let beats = of(point, "beat").cmp(&of(other, "beat"));
    beats == Ordering::Equal || beats != time(point).cmp(&time(other))
}

/// The first track's beat of voice 1 that sounds at `onset` in `measure`, and how long
/// already. A bar without beats has its start.
fn sounding_beat(song: &Song, measure: usize, onset: Duration) -> Option<(usize, Duration)> {
    let first = on_first_track(measure, 0);
    let bar = song.track(first.track)?.measure(first.measure)?;
    let beats = bar
        .voice(first.voice)
        .map_or(0, |voice| voice.beats().len());
    let mut found = (0, onset);
    for beat in 0..beats {
        let at = on_first_track(measure, beat);
        let Some(start) = song.beat_onset(at).ok().flatten() else {
            continue;
        };
        // A beat that starts later has no time since.
        let Ok(since) = onset.checked_sub(start) else {
            break;
        };
        // Grace notes start with their beat: the beat itself is the last of them.
        found = (beat, since);
    }
    Some(found)
}

/// How long `length` lasts at `tempo` quarters a minute, in microseconds.
fn written_micros(tempo: u32, length: Duration) -> i64 {
    // A whole note is four quarters.
    let whole = 240_000_000_u64
        .checked_div(u64::from(tempo.max(1)))
        .unwrap_or(0);
    let micros = whole
        .saturating_mul(length.numerator())
        .checked_div(length.denominator())
        .unwrap_or(0);
    i64::try_from(micros).unwrap_or(i64::MAX)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use super::*;
    use crate::duration::NoteValue;
    use crate::interop::from_gp;
    use crate::test_support::{GUITAR_6, beat, measure, song, track};

    /// The points of the media state: bar, beat, time.
    fn linked(song: &Song) -> Vec<(u64, u64, i64)> {
        let state: Value = serde_json::from_str(song.media_state().unwrap()).unwrap();
        let points = state["points"].as_array().unwrap().iter();
        points
            .map(|point| {
                (
                    point["measure"].as_u64().unwrap(),
                    point["beat"].as_u64().unwrap(),
                    point["media_micros"].as_i64().unwrap(),
                )
            })
            .collect()
    }

    /// Points inside a bar count the first track's beats: with another track in front they
    /// name the beat at the same time, so the recording stays in time.
    #[test]
    fn a_point_inside_a_bar_keeps_its_time_when_the_first_track_changes() {
        let bars = |beats: Vec<gscore_gp::Beat>| vec![measure((4, 4), vec![beats])];
        let notes = |value: u16| {
            let count = usize::from(value);
            (0..count)
                .map(|_| beat(value, &[(1, 3)]))
                .collect::<Vec<_>>()
        };
        let tracks = vec![
            track("Quarters", GUITAR_6, bars(notes(4))),
            track("Eighths", GUITAR_6, bars(notes(8))),
            track("Whole", GUITAR_6, bars(notes(1))),
        ];
        let mut song = from_gp(song(tracks)).unwrap();
        let _ = song.set_tempo(120).unwrap();
        // The bar's start, beat 3 and beat 4: at 120, a quarter is half a second.
        let state = r#"{"points":[{"measure":0,"beat":0,"media_micros":7000000},{"measure":0,"beat":2,"media_micros":8010000},{"measure":0,"beat":3,"media_micros":8520000}]}"#;
        let _ = song.set_media_state(Some(state.to_owned())).unwrap();
        let before = song.media_state().map(str::to_owned);
        let first = TrackIndex::new(0);
        let quarters = [(0, 0, 7_000_000), (0, 2, 8_010_000), (0, 3, 8_520_000)];
        let eighths = [(0, 0, 7_000_000), (0, 4, 8_010_000), (0, 6, 8_520_000)];
        type Edit = fn(&mut Song, TrackIndex) -> Result<Change, ModelError>;
        type Case<'a> = (&'a str, Edit, &'a [(u64, u64, i64)]);
        let edits: [Case<'_>; 5] = [
            ("deleted", |song, first| song.delete_track(first), &eighths),
            (
                "moved away",
                |song, first| song.move_track(first, TrackIndex::new(2)),
                &eighths,
            ),
            // One note for the bar: both lie in it, and the bar's own point is there.
            (
                "a whole note in front",
                |song, first| song.move_track(TrackIndex::new(2), first),
                &quarters[..1],
            ),
            (
                "another track deleted",
                |song, _| song.delete_track(TrackIndex::new(1)),
                &quarters,
            ),
            (
                "a new track",
                |song, first| song.insert_track(first),
                &quarters[..1],
            ),
        ];
        for (what, edit, expected) in edits {
            let change = edit(&mut song, first).unwrap();
            assert_eq!(linked(&song), expected, "{what}");
            song.revert(&change).unwrap();
            assert_eq!(song.media_state(), before.as_deref(), "undone: {what}");
        }
        // Without a point on the bar's start, the first one inside it moves there.
        let state = r#"{"points":[{"measure":0,"beat":2,"media_micros":8010000}]}"#;
        let _ = song.set_media_state(Some(state.to_owned())).unwrap();
        let _ = song.move_track(TrackIndex::new(2), first).unwrap();
        assert_eq!(linked(&song), [(0, 0, 7_010_000)]);
    }

    /// Four quarters in a bar at 120, with a point on each of `points`: beat and time.
    fn quarters(points: &[(u64, i64)]) -> Song {
        let beats = (0..4).map(|fret| beat(4, &[(1, fret)])).collect();
        let bars = vec![measure((4, 4), vec![beats])];
        let mut song = from_gp(song(vec![track("Guitar", GUITAR_6, bars)])).unwrap();
        let _ = song.set_tempo(120).unwrap();
        let points = points.iter();
        let points: Vec<Value> = points
            .map(|(beat, time)| json!({"measure": 0, "beat": beat, "media_micros": time}))
            .collect();
        let state = json!({ "points": points }).to_string();
        let _ = song.set_media_state(Some(state)).unwrap();
        song
    }

    /// The first track's beat `beat`.
    fn at(beat: usize) -> BeatPosition {
        on_first_track(0, beat)
    }

    /// Makes `edit` on [`quarters`] with `points`, checks what the points are then, and that
    /// undo puts them back.
    fn check(
        points: &[(u64, i64)],
        edit: impl FnOnce(&mut Song) -> Result<Change, ModelError>,
        expected: &[(u64, i64)],
    ) {
        let mut song = quarters(points);
        let before = song.media_state().map(str::to_owned);
        let change = edit(&mut song).unwrap();
        let expected: Vec<_> = expected
            .iter()
            .map(|&(beat, time)| (0, beat, time))
            .collect();
        assert_eq!(linked(&song), expected);
        assert!(!song.media_state().unwrap().contains("onset"));
        song.revert(&change).unwrap();
        assert_eq!(song.media_state(), before.as_deref());
    }

    #[test]
    fn a_point_follows_its_note_when_beats_come_and_go_before_it() {
        let points = [(0, 1_000_000), (2, 2_000_000)];
        let quarter = NoteValue::new(4, 0, None).unwrap();
        let insert = |beat| move |song: &mut Song| song.insert_beat(at(beat), quarter);
        let delete = |beat| move |song: &mut Song| song.delete_beat(at(beat));
        check(&points, insert(1), &[(0, 1_000_000), (3, 2_000_000)]);
        check(&points, insert(2), &[(0, 1_000_000), (3, 2_000_000)]);
        check(&points, insert(3), &points);
        // The bar's start stays the bar's.
        check(&points, insert(0), &[(0, 1_000_000), (3, 2_000_000)]);
        check(&points, delete(1), &[(0, 1_000_000), (1, 2_000_000)]);
        check(&points, delete(3), &points);
        // Its own note goes: the next one starts at the same time.
        check(&points, delete(2), &points);
        // The last one goes: beat 3 sounds then, half a second earlier.
        check(&[(3, 2_000_000)], delete(3), &[(2, 1_500_000)]);
    }

    #[test]
    fn a_step_of_several_edits_moves_the_points_once() {
        let eighth = NoteValue::new(8, 0, None).unwrap();
        let replace = |song: &mut Song| {
            song.keep_sync_points(|song| {
                let mut changes = Vec::new();
                for _ in 0..4 {
                    changes.push(song.delete_beat(at(0))?);
                }
                for beat in 0..8 {
                    changes.push(song.insert_beat(at(beat), eighth)?);
                }
                Ok(Change::batch(changes))
            })
        };
        // The bar written again in eighths: beat 3 is the fifth of them.
        check(
            &[(0, 1_000_000), (2, 2_000_000), (3, 2_500_000)],
            replace,
            &[(0, 1_000_000), (4, 2_000_000), (6, 2_500_000)],
        );
        // The note ends up first in the bar, where the bar's own point is.
        let first = |song: &mut Song| {
            song.keep_sync_points(|song| {
                let changes = vec![song.delete_beat(at(0))?, song.delete_beat(at(0))?];
                Ok(Change::batch(changes))
            })
        };
        check(&[(0, 1_000_000), (2, 2_000_000)], first, &[(0, 1_000_000)]);
        check(&[(2, 2_000_000)], first, &[(0, 2_000_000)]);
    }

    #[test]
    fn points_on_bar_starts_are_not_written_again() {
        let mut song = quarters(&[]);
        let state = r#"{ "points": [ {"measure":0, "beat":0, "media_micros":5} ] }"#;
        let _ = song.set_media_state(Some(state.to_owned())).unwrap();
        let _ = song.delete_beat(at(1)).unwrap();
        let _ = song.insert_track(TrackIndex::new(0)).unwrap();
        assert_eq!(song.media_state(), Some(state));
    }

    #[test]
    fn a_failed_edit_leaves_the_points_alone() {
        let mut song = quarters(&[(2, 2_000_000)]);
        let before = song.media_state().map(str::to_owned);
        assert!(song.delete_beat(at(9)).is_err());
        assert_eq!(song.media_state(), before.as_deref());
    }
}
