//! What names bars by their number instead of lying in them: the sync points of a linked
//! or embedded recording and the master track's automations. Inserting or deleting a bar
//! moves them along, so each stays with its bar.
//!
//! A recording is right and the tab gets corrected: no edit moves a sync point in the
//! recording. The bars between two points share the time there, and a deleted bar's point
//! goes to the bar that takes its place, so the bars before it stay where they are heard.
//!
//! Moving bars leaves the sync points where they are: the recording's own order does not
//! change, and points out of its order would make no time map.
//!
//! A linked recording's point inside a bar counts the beats of the first track. When another
//! track becomes the first, the point goes to that track's beat at the same time.

use gscore_gp::model::song::{MasterAutomation, MasterEffectInfo, SyncPoint};
use serde_json::{Value, json};

use super::{Change, ChangeKind};
use crate::duration::Duration;
use crate::error::ModelError;
use crate::position::{BeatIndex, BeatPosition, MeasureIndex, StaffIndex, TrackIndex, VoiceIndex};
use crate::song::Song;

/// A bar inserted into the song or deleted from it.
#[derive(Debug, Clone, Copy)]
pub(super) enum BarEdit {
    Inserted(MeasureIndex),
    Deleted(MeasureIndex),
}

impl BarEdit {
    /// Where the bar `bar` is afterwards; `None` for the deleted one.
    fn follow(self, bar: usize) -> Option<usize> {
        match self {
            BarEdit::Inserted(at) if bar >= at.get() => Some(bar.saturating_add(1)),
            BarEdit::Deleted(at) if bar == at.get() => None,
            BarEdit::Deleted(at) if bar > at.get() => Some(bar.saturating_sub(1)),
            BarEdit::Inserted(_) | BarEdit::Deleted(_) => Some(bar),
        }
    }

    /// [`Self::follow`] for a bar number of a file; one that names no bar stays.
    fn follow_number(self, bar: i32) -> Option<i32> {
        let Ok(index) = usize::try_from(bar) else {
            return Some(bar);
        };
        let moved = self.follow(index)?;
        Some(i32::try_from(moved).unwrap_or(i32::MAX))
    }
}

/// The anchors as they were before a bar edit, for undo.
#[derive(Debug)]
pub(super) struct Anchors {
    media_state: Option<String>,
    sync_points: Vec<SyncPoint>,
    master_effects: Vec<MasterEffectInfo>,
}

impl Anchors {
    /// Moves the anchors of `song` along with `edit`, which was just made by `change`, and
    /// returns both as one change.
    pub(super) fn follow(song: &mut Song, edit: BarEdit, change: Change) -> Change {
        let before = Anchors {
            media_state: song.media_state().map(str::to_owned),
            sync_points: song.inner().sync_points.clone(),
            master_effects: song.inner().gpif_master_effects.clone(),
        };
        let state = before.media_state.as_deref().and_then(|state| {
            moved_state(state, edit, first_bar_micros(song), song.measure_count())
        });
        let sync_points = moved_points(&before.sync_points, edit, song.measure_count());
        let master_effects = moved_effects(&before.master_effects, edit);
        if state.is_none()
            && sync_points == before.sync_points
            && master_effects == before.master_effects
        {
            return change;
        }
        if state.is_some() {
            let _ = song.replace_media_state(state);
        }
        let inner = song.inner_mut();
        inner.sync_points = sync_points;
        inner.gpif_master_effects = master_effects;
        Change {
            kind: ChangeKind::WithAnchors {
                change: Box::new(change),
                before: Box::new(before),
            },
        }
    }

    /// Makes `edit`, which may change which track is the first, and keeps each point inside a
    /// bar where it is heard.
    pub(super) fn keep_beats(
        song: &mut Song,
        edit: impl FnOnce(&mut Song) -> Result<Change, ModelError>,
    ) -> Result<Change, ModelError> {
        let Some((state, onsets)) = beats_inside_bars(song) else {
            return edit(song);
        };
        let before = Anchors {
            media_state: song.media_state().map(str::to_owned),
            sync_points: song.inner().sync_points.clone(),
            master_effects: song.inner().gpif_master_effects.clone(),
        };
        let change = edit(song)?;
        let Some(state) = on_first_track(song, state, &onsets) else {
            return Ok(change);
        };
        let _ = song.replace_media_state(Some(state));
        Ok(Change {
            kind: ChangeKind::WithAnchors {
                change: Box::new(change),
                before: Box::new(before),
            },
        })
    }

    /// Puts the anchors back.
    pub(super) fn restore(&self, song: &mut Song) {
        let _ = song.replace_media_state(self.media_state.clone());
        let inner = song.inner_mut();
        inner.sync_points.clone_from(&self.sync_points);
        inner.gpif_master_effects.clone_from(&self.master_effects);
    }

    /// About how many bytes these keep in memory.
    pub(super) fn size(&self) -> usize {
        let points = self.sync_points.len();
        let state = self.media_state.as_ref().map_or(0, String::len);
        state.saturating_add(points.saturating_mul(size_of::<SyncPoint>()))
    }
}

/// Where a sync point lies, whichever kind it is.
struct Placed {
    bar: usize,
    /// On the bar's first beat, in its first pass.
    opens_bar: bool,
    first_pass: bool,
    /// Its time in the recording, in any unit.
    time: i64,
}

/// The one of `points` that goes to the bar taking the deleted bar's place, in a song of
/// `bars` bars afterwards: the deleted bar's own, unless that next bar has one. Points on
/// further passes of a repeat, or in another order than the bars, leave it open which place
/// comes next; then there is none.
fn inherited(points: &[Option<Placed>], edit: BarEdit, bars: usize) -> Option<usize> {
    let BarEdit::Deleted(at) = edit else {
        return None;
    };
    let at = at.get();
    let next = at.saturating_add(1);
    let opens = |bar| {
        let opens = move |point: &Placed| point.bar == bar && point.opens_bar;
        points
            .iter()
            .position(|point| point.as_ref().is_some_and(opens))
    };
    let own = opens(at).filter(|_| at < bars && opens(next).is_none())?;
    let time = points.get(own)?.as_ref()?.time;
    let in_order = |point: &Placed| {
        point.first_pass && (point.bar == at || (point.bar < at) == (point.time < time))
    };
    let all = points
        .iter()
        .all(|point| point.as_ref().is_some_and(in_order));
    all.then_some(own)
}

/// How long the first bar lasts as written, in microseconds.
fn first_bar_micros(song: &Song) -> i64 {
    let first = MeasureIndex::new(0);
    let track = song.track(TrackIndex::new(0));
    let bar = track.and_then(|track| track.measure(first));
    let Some(time) = bar.and_then(|bar| bar.time_signature().ok()) else {
        return 0;
    };
    let whole_notes = f64::from(time.numerator()) / f64::from(time.denominator()).max(1.0);
    // A whole note is four quarters, and the tempo counts quarters a minute.
    let micros = whole_notes * 240_000_000.0 / f64::from(song.tempo().max(1));
    // At most 255 whole notes at one beat a minute: far inside an `i64`.
    #[allow(clippy::cast_possible_truncation)]
    let micros = micros.round() as i64;
    micros
}

/// The number `key` of a point; 0 when it has none.
fn number(point: &Value, key: &str) -> usize {
    let value = point.get(key).and_then(Value::as_u64).unwrap_or(0);
    usize::try_from(value).unwrap_or(usize::MAX)
}

/// The beat of the first track a point names.
fn beat_of_first_track(measure: usize, beat: usize) -> BeatPosition {
    BeatPosition {
        track: TrackIndex::new(0),
        staff: StaffIndex::new(0),
        measure: MeasureIndex::new(measure),
        voice: VoiceIndex::new(0),
        beat: BeatIndex::new(beat),
    }
}

/// The app's media state, and for each of its points inside a bar when its beat starts in the
/// bar (`None` for the others). `None` when no point lies inside a bar.
fn beats_inside_bars(song: &Song) -> Option<(Value, Vec<Option<Duration>>)> {
    let state: Value = serde_json::from_str(song.media_state()?).ok()?;
    let onset = |point: &Value| {
        let beat = Some(number(point, "beat")).filter(|&beat| beat > 0)?;
        let at = beat_of_first_track(number(point, "measure"), beat);
        song.beat_onset(at).ok().flatten()
    };
    let points = state.get("points")?.as_array()?;
    let onsets: Vec<_> = points.iter().map(onset).collect();
    onsets
        .iter()
        .any(Option::is_some)
        .then_some((state, onsets))
}

/// `state` with each point that had an onset on the first track's beat there; `None` if
/// nothing changes. Where no beat starts then, the point goes to the one sounding, and its
/// time back to that beat's start at the written tempo.
fn on_first_track(song: &Song, mut state: Value, onsets: &[Option<Duration>]) -> Option<String> {
    let points = state.get_mut("points")?.as_array_mut()?;
    let before = points.clone();
    for (point, onset) in points.iter_mut().zip(onsets) {
        let Some(onset) = *onset else { continue };
        let measure = number(point, "measure");
        let Some((beat, since)) = sounding_beat(song, measure, onset) else {
            continue;
        };
        let time = point.get("media_micros").and_then(Value::as_i64);
        if let (Some(time), Some(point)) = (time, point.as_object_mut()) {
            let back = written_micros(song.tempo_at(MeasureIndex::new(measure)), since);
            point.insert("beat".to_owned(), json!(beat));
            point.insert("media_micros".to_owned(), json!(time.saturating_sub(back)));
        }
    }
    if *points == before {
        return None;
    }
    // Two points may have met on one beat: the first one stays.
    let place = |point: &Value| ["measure", "beat", "occurrence"].map(|key| number(point, key));
    let mut taken = std::collections::HashSet::new();
    points.retain(|point| taken.insert(place(point)));
    Some(state.to_string())
}

/// The first track's beat of voice 1 that sounds at `onset` in `measure`, and how long
/// already. A bar without beats has its start.
fn sounding_beat(song: &Song, measure: usize, onset: Duration) -> Option<(usize, Duration)> {
    let first = beat_of_first_track(measure, 0);
    let bar = song.track(first.track)?.measure(first.measure)?;
    let beats = bar
        .voice(first.voice)
        .map_or(0, |voice| voice.beats().len());
    let mut found = (0, onset);
    for beat in 0..beats {
        let at = beat_of_first_track(measure, beat);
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

/// The app's media state with its sync points moved along, or `None` if nothing changes
/// (also for a payload this version cannot read, which stays as it is).
fn moved_state(state: &str, edit: BarEdit, first_bar: i64, bars: usize) -> Option<String> {
    let mut state: Value = serde_json::from_str(state).ok()?;
    let points = state.get_mut("points")?.as_array_mut()?;
    let before = points.clone();
    let bar_of = |point: &Value| {
        let bar = point.get("measure")?.as_u64()?;
        usize::try_from(bar).ok()
    };
    let placed = |point: &Value| {
        let is_zero = |key| point.get(key).and_then(Value::as_u64).unwrap_or(0) == 0;
        Some(Placed {
            bar: bar_of(point)?,
            opens_bar: is_zero("beat") && is_zero("occurrence"),
            first_pass: is_zero("occurrence"),
            time: point.get("media_micros")?.as_i64()?,
        })
    };
    let places: Vec<Option<Placed>> = points.iter().map(placed).collect();
    // The recording's time where the piece begins, if a point says so.
    let mut known = places.iter().flatten();
    let begins = known.find(|point| point.bar == 0 && point.opens_bar);
    let begins = begins.map(|point| point.time);
    let inherited = inherited(&places, edit, bars);
    let mut index = 0_usize;
    points.retain_mut(|point| {
        let inherits = inherited == Some(index);
        index = index.saturating_add(1);
        if inherits {
            // It keeps its number, which is the next bar's now. Nobody placed it there: the
            // next sync may move it.
            if let Some(point) = point.as_object_mut() {
                point.insert("auto".to_owned(), json!(true));
            }
            return true;
        }
        let Some(bar) = bar_of(point) else {
            return true;
        };
        let moved = edit.follow(bar);
        if let (Some(moved), Some(slot)) = (moved, point.get_mut("measure")) {
            *slot = json!(moved);
        }
        moved.is_some()
    });
    // A bar in front of the first plays before it, at the written tempo. Without a point of
    // its own the piece would begin with the recording, where the old first bar may be.
    if let (BarEdit::Inserted(at), Some(begins)) = (edit, begins)
        && at.get() == 0
    {
        let start = json!({
            "measure": 0,
            "beat": 0,
            "media_micros": begins.saturating_sub(first_bar),
            "auto": true,
        });
        points.insert(0, start);
    }
    (*points != before).then(|| state.to_string())
}

fn moved_points(points: &[SyncPoint], edit: BarEdit, bars: usize) -> Vec<SyncPoint> {
    let placed = |point: &SyncPoint| {
        Some(Placed {
            bar: usize::try_from(point.bar_index).ok()?,
            opens_bar: point.position <= 0.0 && point.bar_occurrence == 0,
            first_pass: point.bar_occurrence == 0,
            time: point.frame_offset?,
        })
    };
    let places: Vec<Option<Placed>> = points.iter().map(placed).collect();
    let inherited = inherited(&places, edit, bars);
    let follow = |(index, point): (usize, &SyncPoint)| {
        if inherited == Some(index) {
            return Some(point.clone());
        }
        Some(SyncPoint {
            bar: edit.follow_number(point.bar)?,
            bar_index: edit.follow_number(point.bar_index)?,
            ..point.clone()
        })
    };
    points.iter().enumerate().filter_map(follow).collect()
}

/// The effects with their automation points moved along. The song's first value stays at
/// its beginning, whichever bar that is.
fn moved_effects(effects: &[MasterEffectInfo], edit: BarEdit) -> Vec<MasterEffectInfo> {
    let mut effects = effects.to_vec();
    let is_first = |point: &MasterAutomation| point.bar == 0 && point.position <= 0.0;
    for effect in &mut effects {
        // The bar after a deleted first one may bring a value of its own.
        if let BarEdit::Deleted(at) = edit
            && at.get() == 0
        {
            let next: Vec<String> = effect
                .automations
                .iter()
                .filter(|point| point.bar == 1 && point.position <= 0.0)
                .map(|point| point.automation_type.clone())
                .collect();
            effect
                .automations
                .retain(|point| !is_first(point) || !next.contains(&point.automation_type));
        }
        for point in &mut effect.automations {
            let first = is_first(point);
            point.bar = match edit.follow_number(point.bar) {
                _ if first => 0,
                Some(bar) => bar,
                None => -1,
            };
        }
        effect.automations.retain(|point| point.bar >= 0);
    }
    effects
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use super::*;
    use crate::interop::from_gp;
    use crate::test_support::{GUITAR_6, beat, measure, song, track};

    fn volume(bar: i32, position: f32) -> MasterAutomation {
        MasterAutomation {
            automation_type: "DSPParam_12".to_owned(),
            linear: false,
            bar,
            position,
            visible: true,
            text: None,
            value: format!("{bar}/{position}"),
        }
    }

    /// The bars of the sync points, and the bar and value of each volume point.
    fn anchors(song: &Song) -> (Vec<i32>, Vec<(i32, String)>) {
        let points = song.inner().sync_points.iter();
        let volumes = song.inner().gpif_master_effects[0].automations.iter();
        (
            points.map(|point| point.bar_index).collect(),
            volumes
                .map(|point| (point.bar, point.value.clone()))
                .collect(),
        )
    }

    #[test]
    fn a_files_own_points_stay_with_their_bars_and_undo_exactly() {
        let bars = (0..4).map(|_| measure((4, 4), vec![vec![]])).collect();
        let mut song = from_gp(song(vec![track("Guitar", GUITAR_6, bars)])).unwrap();
        song.inner_mut().sync_points = [0, 1, 3]
            .map(|bar| SyncPoint {
                bar,
                bar_index: bar,
                ..SyncPoint::default()
            })
            .to_vec();
        song.inner_mut().gpif_master_effects = vec![MasterEffectInfo {
            id: "I01_VolumeAndPan".to_owned(),
            by_pass: false,
            parameters: None,
            bypassed_automations: None,
            automations: vec![volume(0, 0.0), volume(1, 0.0), volume(3, 0.5)],
        }];
        let before = anchors(&song);
        let text = |points: &[(i32, &str)]| -> Vec<(i32, String)> {
            let points = points.iter();
            points
                .map(|&(bar, value)| (bar, value.to_owned()))
                .collect()
        };
        for (insert, bar, points, volumes) in [
            (
                true,
                0,
                vec![1, 2, 4],
                text(&[(0, "0/0"), (2, "1/0"), (4, "3/0.5")]),
            ),
            (
                true,
                1,
                vec![0, 2, 4],
                text(&[(0, "0/0"), (2, "1/0"), (4, "3/0.5")]),
            ),
            (
                true,
                4,
                vec![0, 1, 3],
                text(&[(0, "0/0"), (1, "1/0"), (3, "3/0.5")]),
            ),
            (false, 0, vec![0, 2], text(&[(0, "1/0"), (2, "3/0.5")])),
            (false, 1, vec![0, 2], text(&[(0, "0/0"), (2, "3/0.5")])),
            (
                false,
                2,
                vec![0, 1, 2],
                text(&[(0, "0/0"), (1, "1/0"), (2, "3/0.5")]),
            ),
        ] {
            let at = MeasureIndex::new(bar);
            let change = if insert {
                song.insert_measure(at)
            } else {
                song.delete_measure(at)
            }
            .unwrap();
            assert_eq!(anchors(&song), (points, volumes), "{insert} {bar}");
            song.revert(&change).unwrap();
            assert_eq!(anchors(&song), before, "undone: {insert} {bar}");
        }
    }

    #[test]
    fn the_next_bar_inherits_a_deleted_bars_point_only_where_the_order_is_clear() {
        let point = |bar, occurrence, time| SyncPoint {
            bar,
            bar_index: bar,
            bar_occurrence: occurrence,
            frame_offset: Some(time),
            ..SyncPoint::default()
        };
        let delete = |points: &[SyncPoint], bar, bars| -> Vec<(i32, Option<i64>)> {
            let edit = BarEdit::Deleted(MeasureIndex::new(bar));
            let moved = moved_points(points, edit, bars);
            let place = |point: &SyncPoint| (point.bar_index, point.frame_offset);
            moved.iter().map(place).collect()
        };
        let few = [point(0, 0, 10), point(2, 0, 30), point(5, 0, 60)];
        assert_eq!(
            delete(&few, 0, 7),
            [(0, Some(10)), (1, Some(30)), (4, Some(60))]
        );
        assert_eq!(
            delete(&few, 2, 7),
            [(0, Some(10)), (2, Some(30)), (4, Some(60))]
        );
        // The song's last bar has none after it.
        assert_eq!(delete(&few, 5, 5), [(0, Some(10)), (2, Some(30))]);
        // The next bar has its own.
        let every = [point(0, 0, 10), point(1, 0, 20), point(2, 0, 30)];
        assert_eq!(delete(&every, 1, 7), [(0, Some(10)), (1, Some(30))]);
        // Bar 2 played twice: the bar after it follows the second pass, not the first.
        let repeated = [point(0, 0, 10), point(1, 0, 20), point(1, 1, 30)];
        assert_eq!(delete(&repeated, 1, 7), [(0, Some(10))]);
    }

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

    /// The song's tempo changes lie on some track's beats. Deleting that track leaves them in
    /// the song, on another track's beat or in the bar, and undo puts everything back.
    #[test]
    fn a_deleted_tracks_tempo_changes_stay_and_undo_exactly() {
        let bar = |value: u16| {
            let beats = (0..value).map(|_| beat(value, &[(1, 3)])).collect();
            measure((4, 4), vec![beats])
        };
        // Beside the quarters: eighths, with a beat there too, or a whole note without one.
        for other in [8, 1] {
            let tracks = vec![
                track("Quarters", GUITAR_6, vec![bar(4), bar(4)]),
                track("Other", GUITAR_6, vec![bar(other), bar(other)]),
            ];
            let mut song = from_gp(song(tracks)).unwrap();
            let inner = song.inner_mut();
            for (at, tempo) in [(2, 90), (3, 140)] {
                let beat = &mut inner.tracks[0].measures[1].voices[0].beats[at];
                let table = beat.effect.mix_table_change.get_or_insert_default();
                table.tempo = Some(gscore_gp::MixTableItem {
                    value: tempo,
                    duration: 0,
                    all_tracks: false,
                });
            }
            inner.import_mix_tables();
            let points = song.tempo_points();
            assert_eq!(points.len(), 2, "{points:?}");
            // Any track edit numbers the bars, which this song's are not yet.
            let moved = song.move_track(TrackIndex::new(0), TrackIndex::new(1));
            song.revert(&moved.unwrap()).unwrap();
            let before = format!("{:?}", song.inner());
            let change = song.delete_track(TrackIndex::new(0)).unwrap();
            assert_eq!(song.tempo_points(), points, "beside 1/{other}");
            song.revert(&change).unwrap();
            assert_eq!(format!("{:?}", song.inner()), before, "undone: 1/{other}");
        }
    }

    #[test]
    fn a_media_state_this_version_cannot_read_stays_as_it_is() {
        for state in [
            "",
            "{",
            "[]",
            r#"{"points":3}"#,
            r#"{"points":[{"measure":"x"}]}"#,
        ] {
            assert_eq!(
                moved_state(state, BarEdit::Inserted(MeasureIndex::new(0)), 1, 4),
                None
            );
        }
    }
}
